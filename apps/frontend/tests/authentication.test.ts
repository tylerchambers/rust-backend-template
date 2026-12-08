import { expect, test } from "bun:test";
import { createBackendClient } from "rust-backend-template-sdk";
import {
	Authentication,
	AuthenticationError,
	authenticationMessage,
} from "../src/infrastructure/authentication";
import { parseCsrfCookie } from "../src/infrastructure/browser";
import { createWorkspaceServices } from "../src/infrastructure/workspaceClient";
import {
	WorkspaceHttpError,
	workspaceError,
} from "../src/infrastructure/workspaceResponse";

const origin = "https://workspace.example";
const cookie = "a".repeat(64);
const signal = new AbortController().signal;
const account = {
	user_id: "0199cf64-3983-790b-8f65-1c61039eb75c",
	email: "person@localhost",
};

async function rejectionMessage(request: Promise<unknown>): Promise<string> {
	try {
		await request;
	} catch (error) {
		return workspaceError(error);
	}
	throw new Error("Expected the request to fail.");
}

function adapter(
	serve: (request: Request) => Response | Promise<Response>,
	csrf: () => string = () => cookie,
): Authentication {
	const client = createBackendClient(origin, csrf);
	client.use({ onRequest: ({ request }) => serve(request) });
	return new Authentication(client, () => ({
		Origin: origin,
		"x-csrf-token": csrf(),
	}));
}

test("only deliberate authentication errors are displayed to users", () => {
	expect(authenticationMessage(new AuthenticationError("Sign in again."))).toBe(
		"Sign in again.",
	);
	expect(authenticationMessage(new Error("private detail"))).toBe(
		"The service could not be reached. Check your connection and try again.",
	);
	expect(authenticationMessage("private detail", "Session unavailable.")).toBe(
		"Session unavailable.",
	);
	expect(workspaceError(new WorkspaceHttpError(401))).toBe(
		"Your session has expired. Sign in again to continue.",
	);
	expect(workspaceError(new WorkspaceHttpError(403))).toBe(
		"You don’t have permission to perform this action.",
	);
	expect(workspaceError(new WorkspaceHttpError(418, "Custom copy."))).toBe(
		"Custom copy.",
	);
	expect(authenticationMessage(new WorkspaceHttpError(429))).toContain(
		"Too many requests",
	);
});

test("an authenticated account comes from the current session, not a saved identity", async () => {
	const auth = adapter((request) => {
		expect(request.url).toBe(`${origin}/v1/me`);
		expect(request.cache).toBe("no-store");
		return Response.json(account);
	});
	expect(await auth.currentAccount(signal)).toEqual({
		id: account.user_id,
		email: account.email,
	});
});

test("only an unauthorized identity response means signed out", async () => {
	const denied = adapter(() =>
		Response.json({ code: "unauthenticated" }, { status: 401 }),
	);
	expect(await denied.currentAccount(signal)).toBeNull();
	for (const status of [403, 503]) {
		const unavailable = adapter(() =>
			Response.json({ code: "failure" }, { status }),
		);
		await expect(unavailable.currentAccount(signal)).rejects.toBeInstanceOf(
			WorkspaceHttpError,
		);
	}
	const malformed = adapter(() => Response.json({ email: account.email }));
	await expect(malformed.currentAccount(signal)).rejects.toBeInstanceOf(
		AuthenticationError,
	);
});

test("a new browser obtains the CSRF cookie from the inert page before requesting a link", async () => {
	let token = "";
	const paths: string[] = [];
	const auth = adapter(
		async (request) => {
			const path = new URL(request.url).pathname;
			paths.push(`${request.method} ${path}`);
			if (path === "/v1/auth/confirmation") {
				token = cookie;
				return new Response("<!doctype html><title>Confirm sign in</title>", {
					headers: { "Content-Type": "text/html" },
				});
			}
			expect(request.headers.get("x-csrf-token")).toBe(cookie);
			expect(await request.json()).toEqual({ email: account.email });
			return new Response(null, { status: 202 });
		},
		() => token,
	);
	await auth.requestLink(`  ${account.email}  `);
	expect(paths).toEqual(["GET /v1/auth/confirmation", "POST /v1/auth/request"]);
});

test("a missing CSRF cookie after bootstrap never initiates a login request", async () => {
	const methods: string[] = [];
	const auth = adapter(
		(request) => {
			methods.push(request.method);
			return new Response("<!doctype html>");
		},
		() => "",
	);
	await expect(auth.requestLink(account.email)).rejects.toBeInstanceOf(
		AuthenticationError,
	);
	expect(methods).toEqual(["GET"]);
});

test("a restored session also bootstraps a missing CSRF cookie before mounting writable pages", async () => {
	let token = "";
	const paths: string[] = [];
	const auth = adapter(
		(request) => {
			const path = new URL(request.url).pathname;
			paths.push(path);
			if (path === "/v1/me") return Response.json(account);
			token = cookie;
			return new Response("<!doctype html>");
		},
		() => token,
	);
	expect(await auth.currentAccount(signal)).toEqual({
		id: account.user_id,
		email: account.email,
	});
	expect(paths).toEqual(["/v1/me", "/v1/auth/confirmation"]);
});

test("cancelling identity lookup during CSRF preparation aborts the confirmation request", async () => {
	const controller = new AbortController();
	const auth = adapter(
		(request) => {
			if (request.url === `${origin}/v1/me`) return Response.json(account);
			expect(request.url).toBe(`${origin}/v1/auth/confirmation`);
			controller.abort();
			request.signal.throwIfAborted();
			return new Response(null);
		},
		() => "",
	);
	await expect(auth.currentAccount(controller.signal)).rejects.toMatchObject({
		name: "AbortError",
	});
});

test("rate limits do not look like a successful link request", async () => {
	const auth = adapter(() =>
		Response.json({ code: "rate_limited" }, { status: 429 }),
	);
	expect(await rejectionMessage(auth.requestLink(account.email))).toContain(
		"Too many requests",
	);
});

test("sign-out uses the backend; a server failure is not a confirmed sign-out", async () => {
	const auth = adapter((request) => {
		expect(request.url).toBe(`${origin}/v1/auth/logout`);
		expect(request.method).toBe("POST");
		expect(request.headers.get("x-csrf-token")).toBe(cookie);
		return new Response(null, { status: 204 });
	});
	await auth.signOut();
	const unavailable = adapter(() =>
		Response.json({ code: "unavailable" }, { status: 503 }),
	);
	await expect(unavailable.signOut()).rejects.toBeInstanceOf(
		WorkspaceHttpError,
	);
});

test("CSRF cookie parsing tolerates whitespace and rejects duplicate csrf cookies", () => {
	expect(parseCsrfCookie(`other=1;__Host-csrf=${cookie}; another=2`)).toBe(
		cookie,
	);
	expect(
		parseCsrfCookie(`__Host-csrf=${cookie}; __Host-csrf=${"b".repeat(64)}`),
	).toBe("");
	expect(parseCsrfCookie(`csrf=${cookie}`)).toBe("");
	expect(parseCsrfCookie("other=1")).toBe("");
});

test("sign-in confirmation reports rate limits distinctly", async () => {
	const auth = adapter(() =>
		Response.json({ code: "rate_limited" }, { status: 429 }),
	);
	expect(await rejectionMessage(auth.confirmLink("a".repeat(64)))).toContain(
		"Too many requests",
	);
});

test("concurrent CSRF bootstraps share one confirmation request and survive a single caller abort", async () => {
	let token = "";
	let confirmationRequests = 0;
	const gate = Promise.withResolvers<Response>();
	const auth = adapter(
		async (request) => {
			if (new URL(request.url).pathname === "/v1/auth/confirmation") {
				confirmationRequests += 1;
				return await gate.promise;
			}
			return new Response(null, { status: 204 });
		},
		() => token,
	);
	const firstAbort = new AbortController();
	const secondAbort = new AbortController();
	const first = auth.prepareWrite(firstAbort.signal);
	const second = auth.prepareWrite(secondAbort.signal);
	firstAbort.abort(new DOMException("Cancelled", "AbortError"));
	await expect(first).rejects.toMatchObject({ name: "AbortError" });
	token = cookie;
	gate.resolve(new Response("<!doctype html>"));
	expect(await second).toEqual({ Origin: origin, "x-csrf-token": cookie });
	expect(confirmationRequests).toBe(1);
});

test("workspace client bootstraps missing CSRF on mutating writes and ignores /v1/auth/confirm 401s", async () => {
	let token = "";
	const paths: string[] = [];
	let unauthenticatedCalls = 0;
	const services = createWorkspaceServices({
		baseUrl: origin,
		readCsrf: () => token,
		fetch: async (request) => {
			const path = new URL(request.url).pathname;
			paths.push(`${request.method} ${path}`);
			if (path === "/v1/auth/confirmation") {
				token = cookie;
				return new Response("<!doctype html>");
			}
			if (request.method === "POST" && path === "/v1/organizations") {
				expect(request.headers.get("x-csrf-token")).toBe(cookie);
				return Response.json({ id: account.user_id }, { status: 201 });
			}
			if (path === "/v1/auth/confirm") {
				return Response.json({ code: "unauthenticated" }, { status: 401 });
			}
			return Response.json({ code: "unauthenticated" }, { status: 401 });
		},
		onUnauthenticated: () => {
			unauthenticatedCalls += 1;
		},
	});

	const created = await services.client.POST("/v1/organizations", {
		params: { header: { Origin: origin, "x-csrf-token": "" } },
		body: { name: "Bootstrapped" },
	});
	expect(created.response.status).toBe(201);
	expect(paths).toEqual([
		"GET /v1/auth/confirmation",
		"POST /v1/organizations",
	]);

	await expect(
		services.authentication.confirmLink("0".repeat(64)),
	).rejects.toBeInstanceOf(WorkspaceHttpError);
	expect(unauthenticatedCalls).toBe(0);

	await services.client.GET("/v1/organizations");
	expect(unauthenticatedCalls).toBe(1);
});

test("blocked cookies during workspace writes fail before sending the write with a clear message", async () => {
	const methods: string[] = [];
	const services = createWorkspaceServices({
		baseUrl: origin,
		readCsrf: () => "",
		fetch: async (request) => {
			methods.push(request.method);
			return new Response("<!doctype html>");
		},
		onUnauthenticated: () => {},
	});
	let failure: unknown;
	try {
		await services.client.POST("/v1/organizations", {
			params: { header: { Origin: origin, "x-csrf-token": "" } },
			body: { name: "Blocked" },
		});
	} catch (error) {
		failure = error;
	}
	expect(methods).toEqual(["GET"]);
	expect(workspaceError(failure)).toBe(
		"Allow cookies for this site to continue.",
	);
});

test("account writes send the CSRF header and put confirmation codes only in the request body", async () => {
	const writes: [string, string, unknown][] = [];
	const auth = adapter(async (request) => {
		const path = new URL(request.url).pathname;
		expect(request.headers.get("x-csrf-token")).toBe(cookie);
		expect(request.headers.get("Origin")).toBe(origin);
		writes.push([
			request.method,
			path,
			request.body ? await request.json() : null,
		]);
		return new Response(null, {
			status: path.endsWith("/request") ? 202 : 204,
		});
	});
	await auth.requestEmailChange("  person@example.test ");
	await auth.confirmEmailChange(" proof ");
	await auth.deleteAccount();
	expect(writes).toEqual([
		["POST", "/v1/me/email/request", { email: "person@example.test" }],
		["POST", "/v1/me/email/confirm", { token: "proof" }],
		["DELETE", "/v1/me", null],
	]);
});

test("only a recent-sign-in rejection tells the user to sign out and use a new link", async () => {
	const denied = (code: string) =>
		adapter(() => Response.json({ code }, { status: 403 }));
	expect(
		await rejectionMessage(denied("recent_sign_in_required").deleteAccount()),
	).toContain("Sign out and sign in again");
	expect(
		await rejectionMessage(
			denied("recent_sign_in_required").requestEmailChange(account.email),
		),
	).toContain("within 10 minutes");
	expect(await rejectionMessage(denied("forbidden").deleteAccount())).toContain(
		"Refresh the page",
	);
	const conflict = adapter(() =>
		Response.json({ code: "conflict" }, { status: 409 }),
	);
	expect(
		await rejectionMessage(conflict.confirmEmailChange("proof")),
	).toContain("already belongs to an account");
	expect(await rejectionMessage(conflict.deleteAccount())).toContain(
		"another active member an administrator",
	);
});
