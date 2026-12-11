import { expect, test } from "bun:test";
import {
	CsrfUnavailableError,
	cookieCsrfToken,
	createCustomerClient,
	parseCsrfCookie,
} from "../src/index";

const baseUrl = "https://workspace.example";
const cookie = "a".repeat(64);
const bootstrapPath = "/v1/auth/csrf";

function aborted(): DOMException {
	return new DOMException("Cancelled", "AbortError");
}

test("CSRF cookie parsing tolerates whitespace and rejects duplicate or malformed cookies", () => {
	expect(parseCsrfCookie(`other=1;__Host-csrf=${cookie}; another=2`)).toBe(
		cookie,
	);
	expect(
		parseCsrfCookie(`__Host-csrf=${cookie}; __Host-csrf=${"b".repeat(64)}`),
	).toBe("");
	expect(parseCsrfCookie(`csrf=${cookie}`)).toBe("");
	expect(parseCsrfCookie(`__Host-csrf=${"z".repeat(64)}`)).toBe("");
	expect(parseCsrfCookie("other=1")).toBe("");
});

test("a valid cookie is used without calling the bootstrap endpoint", async () => {
	const token = cookieCsrfToken({
		baseUrl,
		bootstrapPath,
		readCookie: () => cookie,
		fetch: () => {
			throw new Error("unexpected bootstrap");
		},
	});
	expect(await token(new AbortController().signal)).toBe(cookie);
});

test("concurrent writes share one bootstrap that survives a single caller abort", async () => {
	let stored = "";
	const requests: string[] = [];
	const gate = Promise.withResolvers<Response>();
	const token = cookieCsrfToken({
		baseUrl,
		bootstrapPath,
		readCookie: () => stored,
		fetch: async (request) => {
			requests.push(`${request.method} ${request.url}`);
			return await gate.promise;
		},
	});
	const firstAbort = new AbortController();
	const first = token(firstAbort.signal);
	const second = token(new AbortController().signal);
	firstAbort.abort(aborted());
	await expect(first).rejects.toMatchObject({ name: "AbortError" });
	stored = cookie;
	gate.resolve(new Response(null, { status: 204 }));
	expect(await second).toBe(cookie);
	expect(requests).toEqual([`GET ${baseUrl}${bootstrapPath}`]);
});

test("a bootstrap starts cleanly immediately after the final waiter aborts", async () => {
	let stored = "";
	let calls = 0;
	const token = cookieCsrfToken({
		baseUrl,
		bootstrapPath,
		readCookie: () => stored,
		fetch: (request) => {
			calls += 1;
			if (calls === 1) {
				return new Promise<Response>((_, reject) => {
					request.signal.addEventListener(
						"abort",
						() => reject(request.signal.reason),
						{ once: true },
					);
				});
			}
			stored = cookie;
			return Promise.resolve(new Response(null, { status: 204 }));
		},
	});
	const controller = new AbortController();
	const first = token(controller.signal);
	controller.abort(aborted());
	// Start again before the first fetch's rejection microtask settles.
	const second = token(new AbortController().signal);
	await expect(first).rejects.toThrow("Cancelled");
	expect(await second).toBe(cookie);
	expect(calls).toBe(2);
});

test("bootstrap failures and refused cookies are distinct CSRF errors", async () => {
	const failed = cookieCsrfToken({
		baseUrl,
		bootstrapPath,
		readCookie: () => "",
		fetch: async () => new Response(null, { status: 503 }),
	});
	const failure = await failed(new AbortController().signal).catch(
		(error: unknown) => error,
	);
	expect(failure).toMatchObject({ reason: "bootstrap", status: 503 });
	expect(failure).toBeInstanceOf(CsrfUnavailableError);

	const refused = cookieCsrfToken({
		baseUrl,
		bootstrapPath,
		readCookie: () => "",
		fetch: async () => new Response(null, { status: 204 }),
	});
	const refusal = await refused(new AbortController().signal).catch(
		(error: unknown) => error,
	);
	expect(refusal).toBeInstanceOf(CsrfUnavailableError);
	expect(refusal).toMatchObject({ reason: "cookie", status: undefined });

	const lost = new TypeError("Connection lost");
	const unreachable = cookieCsrfToken({
		baseUrl,
		bootstrapPath,
		readCookie: () => "",
		fetch: async () => {
			throw lost;
		},
	});
	const outage = await unreachable(new AbortController().signal).catch(
		(error: unknown) => error,
	);
	expect(outage).toBeInstanceOf(CsrfUnavailableError);
	expect(outage).toMatchObject({ reason: "bootstrap", cause: lost });
});

test("the bootstrap endpoint resolves under a path-prefixed baseUrl like API requests", async () => {
	const urls: string[] = [];
	let stored = "";
	const token = cookieCsrfToken({
		baseUrl: "https://host.example/api/",
		bootstrapPath,
		readCookie: () => stored,
		fetch: async (request) => {
			urls.push(request.url);
			stored = cookie;
			return new Response(null, { status: 204 });
		},
	});
	expect(await token(new AbortController().signal)).toBe(cookie);
	expect(urls).toEqual([`https://host.example/api${bootstrapPath}`]);
});

test("the client never caches or follows redirects and attaches Origin and CSRF proof to writes only", async () => {
	const seen: Array<[string, string | null, string | null]> = [];
	const client = createCustomerClient({
		baseUrl: `${baseUrl}/`,
		csrfToken: async () => cookie,
		fetch: async (request) => {
			expect(request.cache).toBe("no-store");
			expect(request.redirect).toBe("error");
			seen.push([
				request.method,
				request.headers.get("Origin"),
				request.headers.get("x-csrf-token"),
			]);
			return Response.json([]);
		},
	});
	await client.GET("/v1/organizations");
	await client.POST("/v1/organizations", { body: { name: "Acme" } });
	expect(seen).toEqual([
		["GET", null, null],
		["POST", baseUrl, cookie],
	]);
});

test("a failed CSRF source prevents the write from being sent", async () => {
	const methods: string[] = [];
	const client = createCustomerClient({
		baseUrl,
		csrfToken: async () => {
			throw new CsrfUnavailableError("cookie");
		},
		fetch: async (request) => {
			methods.push(request.method);
			return Response.json({});
		},
	});
	await expect(
		client.POST("/v1/organizations", { body: { name: "Acme" } }),
	).rejects.toBeInstanceOf(CsrfUnavailableError);
	expect(methods).toEqual([]);
});

test("a bootstrap that fails after its only waiter aborted is not an unhandled rejection", async () => {
	const controller = new AbortController();
	const gate = Promise.withResolvers<Response>();
	const token = cookieCsrfToken({
		baseUrl,
		bootstrapPath,
		readCookie: () => "",
		// Abort while the bootstrap starts, before the waiter subscribes to it.
		fetch: () => {
			controller.abort(aborted());
			return gate.promise;
		},
	});
	const pending = token(controller.signal);
	await expect(pending).rejects.toMatchObject({ name: "AbortError" });
	gate.resolve(new Response(null, { status: 503 }));
	// Let the orphaned bootstrap settle; bun fails the test on an unhandled rejection.
	await new Promise((resolve) => setTimeout(resolve, 0));
});
