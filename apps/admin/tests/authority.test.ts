import { expect, test } from "bun:test";
import {
	CsrfUnavailableError,
	cookieCsrfToken,
	createAdminClient,
	parseCsrfCookie,
} from "rust-backend-template-sdk";
import { AdminApi, ChangeError, errorMessage } from "../src/api";
import { projects } from "../src/catalog";

const origin = "https://admin.example.test";
const operatorId = "019d2fa2-99f8-7d09-87ba-12df307e99ed";
const csrf = "a".repeat(64);

function adminApi(
	fetch: (request: Request) => Promise<Response>,
	cookieHeader: () => string = () => `__Host-csrf=${csrf}`,
): AdminApi {
	const csrfToken = cookieCsrfToken({
		baseUrl: origin,
		bootstrapPath: "/v1/admin/auth/confirmation",
		readCookie: () => parseCsrfCookie(cookieHeader()),
		fetch,
	});
	return new AdminApi(createAdminClient({ baseUrl: origin, csrfToken, fetch }));
}

test("sign-in prepares CSRF then submits the six-digit mailbox proof only to the operator endpoint", async () => {
	let cookies = "";
	const requests: {
		url: string;
		method: string;
		token: string | null;
		body: unknown;
	}[] = [];
	const fetch = async (request: Request) => {
		const url = new URL(request.url);
		expect(url.origin).toBe(origin);
		requests.push({
			url: url.pathname + url.search,
			method: request.method,
			token: request.headers.get("x-csrf-token"),
			body: request.body ? await request.json() : null,
		});
		if (url.pathname === "/v1/admin/auth/confirmation") {
			cookies = `__Host-csrf=${csrf}`;
			return new Response("", { status: 200 });
		}
		return new Response(null, {
			status: url.pathname.endsWith("/request") ? 202 : 204,
		});
	};
	const api = adminApi(fetch, () => cookies);
	await api.requestCode(" operator@example.test ");
	await api.confirmCode("operator@example.test", "001234");
	expect(requests).toEqual([
		{
			url: "/v1/admin/auth/confirmation",
			method: "GET",
			token: null,
			body: null,
		},
		{
			url: "/v1/admin/auth/request",
			method: "POST",
			token: csrf,
			body: { email: "operator@example.test" },
		},
		{
			url: "/v1/admin/auth/confirm",
			method: "POST",
			token: csrf,
			body: { email: "operator@example.test", code: "001234" },
		},
	]);
});

test("ambiguous CSRF cookies prevent confirmation, even with a valid-looking mailbox proof", async () => {
	const paths: string[] = [];
	const fetch = async (request: Request) => {
		paths.push(new URL(request.url).pathname);
		return new Response(null, { status: 200 });
	};
	const failure = await adminApi(
		fetch,
		() => `__Host-csrf=${csrf}; __Host-csrf=${csrf}`,
	)
		.confirmCode("operator@example.test", "000001")
		.catch((error: unknown) => error);
	expect(failure).toBeInstanceOf(CsrfUnavailableError);
	expect(errorMessage(failure)).toBe(
		"Allow cookies for this site to continue.",
	);
	expect(paths).toEqual(["/v1/admin/auth/confirmation"]);
});

test("a project confirmation retains its reviewed version and explains a rejected conflict", async () => {
	const requestBodies: unknown[] = [];
	const fetch = async (request: Request) => {
		expect(new URL(request.url).pathname).toBe(
			`/v1/admin/projects/${operatorId}/archive`,
		);
		requestBodies.push(await request.json());
		return Response.json({ code: "conflict" }, { status: 409 });
	};
	const api = adminApi(fetch);
	const project = {
		id: operatorId,
		name: "Quarterly close",
		archived: false,
		version: 7,
		organization_id: "b340a05b-bcaf-4bcb-bfe2-e2300ccf32af",
		organization_name: "Finance",
		organization_archived: false,
	};
	const draft = projects.change(project);
	if (!draft || typeof draft === "string")
		throw new Error("Expected archive action");
	project.version = 8;
	await expect(api.change(draft, "  Superseded project  ")).rejects.toThrow(
		"review the current version",
	);
	expect(requestBodies).toEqual([{ reason: "Superseded project", version: 7 }]);
});

test("blank, multiline and overlong reasons cannot submit an operator revocation", async () => {
	const requests: string[] = [];
	const fetch = async (request: Request) => {
		requests.push(request.url);
		return new Response(null, { status: 204 });
	};
	const api = adminApi(fetch);
	for (const reason of ["   ", "line one\nline two", "x".repeat(501)]) {
		await expect(
			api.change(
				{ resource: "operators", action: "revoke", id: operatorId },
				reason,
			),
		).rejects.toThrow();
	}
	expect(requests).toEqual([]);
});

test("rejecting removal of the final operator explains how to preserve platform access", async () => {
	const fetch = async () =>
		Response.json({ code: "conflict" }, { status: 409 });
	await expect(
		adminApi(fetch).change(
			{ resource: "operators", action: "revoke", id: operatorId },
			"Transfer responsibility",
		),
	).rejects.toThrow("Provision another operator first");
});

test("an unconfirmed provision directs the operator to verify before retrying", async () => {
	for (const status of [502, 503, 504, null]) {
		const fetch = async () => {
			if (status === null) throw new TypeError("Connection lost");
			return new Response(null, { status });
		};
		await expect(
			adminApi(fetch).provision(
				"operator@example.test",
				"Transfer responsibility",
			),
		).rejects.toMatchObject({
			outcome: "unknown",
			message: expect.stringContaining(
				"check the audit log before trying again",
			),
		});
	}
});

test("a failed CSRF preflight is not an unconfirmed or rejected write", async () => {
	const methods: string[] = [];
	const fetch = async (request: Request) => {
		methods.push(request.method);
		return new Response(null, { status: 503 });
	};
	const failed = adminApi(fetch, () => "").provision(
		"operator@example.test",
		"Transfer responsibility",
	);
	await expect(failed).rejects.toMatchObject({ status: 503 });
	await expect(failed).rejects.not.toBeInstanceOf(ChangeError);
	expect(methods).toEqual(["GET"]);
});

test("concurrent operator writes share a single CSRF bootstrap request", async () => {
	let cookies = "";
	let bootstraps = 0;
	let releaseBootstrap = () => {};
	const gate = new Promise<void>((resolve) => {
		releaseBootstrap = resolve;
	});
	const fetch = async (request: Request) => {
		const path = new URL(request.url).pathname;
		if (path === "/v1/admin/auth/confirmation") {
			bootstraps += 1;
			await gate;
			cookies = `__Host-csrf=${csrf}`;
			return new Response("<html/>", { status: 200 });
		}
		return new Response(null, { status: 202 });
	};
	const api = adminApi(fetch, () => cookies);
	const first = api.requestCode("a@example.test");
	const second = api.requestCode("b@example.test");
	releaseBootstrap();
	await Promise.all([first, second]);
	expect(bootstraps).toBe(1);
});

test("an unreachable CSRF bootstrap is a send failure, not an unknown write outcome", async () => {
	const methods: string[] = [];
	const fetch = async (request: Request) => {
		methods.push(request.method);
		throw new TypeError("Connection lost");
	};
	const failure = await adminApi(fetch, () => "")
		.provision("operator@example.test", "Transfer responsibility")
		.catch((error: unknown) => error);
	expect(failure).not.toBeInstanceOf(ChangeError);
	expect(failure).toBeInstanceOf(CsrfUnavailableError);
	expect(errorMessage(failure)).toBe(
		"The service could not prepare a secure request. Please try again.",
	);
	expect(methods).toEqual(["GET"]);
});
