import { expect, test } from "bun:test";
import { requestMessages } from "@repo/ui/lib/messages";
import { CsrfUnavailableError } from "rust-backend-template-sdk";
import {
	type Authentication,
	authenticationMessage,
} from "../src/infrastructure/authentication";
import { createWorkspaceServices } from "../src/infrastructure/workspaceClient";
import {
	AuthenticationError,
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
	return createWorkspaceServices({
		baseUrl: origin,
		readCsrfCookie: csrf,
		fetch: async (request) => await serve(request),
		onUnauthenticated: () => {},
	}).authentication;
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
		requestMessages.forbidden,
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

test("a new browser obtains the CSRF cookie from the bootstrap endpoint before requesting a link", async () => {
	let token = "";
	const paths: string[] = [];
	const auth = adapter(
		async (request) => {
			const path = new URL(request.url).pathname;
			paths.push(`${request.method} ${path}`);
			if (path === "/v1/auth/csrf") {
				token = cookie;
				return new Response(null, { status: 204 });
			}
			expect(request.headers.get("x-csrf-token")).toBe(cookie);
			expect(request.headers.get("x-captcha-token")).toBe("captcha-token");
			expect(await request.json()).toEqual({ email: account.email });
			return new Response(null, { status: 202 });
		},
		() => token,
	);
	await auth.requestSignIn(`  ${account.email}  `, "captcha-token");
	expect(paths).toEqual(["GET /v1/auth/csrf", "POST /v1/auth/request"]);
});

test("a missing CSRF cookie after bootstrap never initiates a login request", async () => {
	const methods: string[] = [];
	const auth = adapter(
		(request) => {
			methods.push(request.method);
			return new Response(null, { status: 204 });
		},
		() => "",
	);
	await expect(
		auth.requestSignIn(account.email, "captcha-token"),
	).rejects.toBeInstanceOf(CsrfUnavailableError);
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
			return new Response(null, { status: 204 });
		},
		() => token,
	);
	expect(await auth.currentAccount(signal)).toEqual({
		id: account.user_id,
		email: account.email,
	});
	expect(paths).toEqual(["/v1/me", "/v1/auth/csrf"]);
});

test("cancelling identity lookup during CSRF preparation aborts the CSRF bootstrap", async () => {
	const controller = new AbortController();
	const auth = adapter(
		(request) => {
			if (request.url === `${origin}/v1/me`) return Response.json(account);
			expect(request.url).toBe(`${origin}/v1/auth/csrf`);
			controller.abort();
			request.signal.throwIfAborted();
			return new Response(null, { status: 204 });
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
	expect(
		await rejectionMessage(auth.requestSignIn(account.email, "captcha-token")),
	).toContain("Too many requests");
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

test("code sign-in preserves leading zeroes and sends the proof only in the protected request body", async () => {
	const auth = adapter(async (request) => {
		expect(request.url).toBe(`${origin}/v1/auth/confirm`);
		expect(request.method).toBe("POST");
		expect(request.headers.get("x-csrf-token")).toBe(cookie);
		expect(await request.json()).toEqual({
			email: account.email,
			code: "012345",
		});
		return Response.json({ user_id: account.user_id });
	});
	await auth.confirmSignIn({ email: account.email, code: "012345" });
});

test("sign-in confirmation reports rate limits distinctly", async () => {
	const auth = adapter(() =>
		Response.json({ code: "rate_limited" }, { status: 429 }),
	);
	expect(
		await rejectionMessage(auth.confirmSignIn({ token: "a".repeat(64) })),
	).toContain("Too many requests");
});

test("workspace client bootstraps missing CSRF on mutating writes and ignores /v1/auth/confirm 401s", async () => {
	let token = "";
	const paths: string[] = [];
	let unauthenticatedCalls = 0;
	const services = createWorkspaceServices({
		baseUrl: origin,
		readCsrfCookie: () => token,
		fetch: async (request) => {
			const path = new URL(request.url).pathname;
			paths.push(`${request.method} ${path}`);
			if (path === "/v1/auth/csrf") {
				token = cookie;
				return new Response(null, { status: 204 });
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
		body: { name: "Bootstrapped" },
	});
	expect(created.response.status).toBe(201);
	expect(paths).toEqual(["GET /v1/auth/csrf", "POST /v1/organizations"]);

	await expect(
		services.authentication.confirmSignIn({ token: "0".repeat(64) }),
	).rejects.toBeInstanceOf(WorkspaceHttpError);
	expect(unauthenticatedCalls).toBe(0);

	await services.client.GET("/v1/organizations");
	expect(unauthenticatedCalls).toBe(1);
});

test("blocked cookies during workspace writes fail before sending the write with a clear message", async () => {
	const methods: string[] = [];
	const services = createWorkspaceServices({
		baseUrl: origin,
		readCsrfCookie: () => "",
		fetch: async (request) => {
			methods.push(request.method);
			return new Response(null, { status: 204 });
		},
		onUnauthenticated: () => {},
	});
	let failure: unknown;
	try {
		await services.client.POST("/v1/organizations", {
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

test("a pending email change reports the server's destination and whether this session can confirm", async () => {
	const expiresAt = "2026-12-09T13:15:00Z";
	const auth = adapter(() =>
		Response.json({
			pending: {
				email: account.email,
				expires_at: expiresAt,
				requested_in_this_session: false,
			},
		}),
	);
	expect(await auth.pendingEmailChange(signal)).toEqual({
		email: account.email,
		expiresAt,
		requestedInThisSession: false,
	});
	expect(
		await adapter(() => Response.json({ pending: null })).pendingEmailChange(
			signal,
		),
	).toBeNull();
	await expect(
		adapter(() => Response.json({})).pendingEmailChange(signal),
	).rejects.toThrow();
});

test("account deletion review rejects incomplete membership evidence instead of trusting a partial list", async () => {
	const row = {
		id: account.user_id,
		name: "Solo",
		archived: true,
		only_member: true,
	};
	const auth = adapter(() => Response.json([row]));
	expect(await auth.deletionBlockers(signal)).toEqual([
		{ id: row.id, name: row.name, archived: true, onlyMember: true },
	]);
	await expect(
		adapter(() =>
			Response.json([row, { ...row, only_member: null }]),
		).deletionBlockers(signal),
	).rejects.toThrow();
	await expect(
		adapter(() => Response.json([], { status: 503 })).deletionBlockers(signal),
	).rejects.toBeInstanceOf(WorkspaceHttpError);
	await expect(
		adapter(() => Response.json([], { status: 206 })).deletionBlockers(signal),
	).rejects.toBeInstanceOf(WorkspaceHttpError);
});

test("deleting a blocker submits the reviewed archive state and surfaces stale authorization", async () => {
	const blocker = {
		id: account.user_id,
		name: "Solo",
		archived: true,
		onlyMember: true,
	};
	const auth = adapter((request) => {
		expect(request.method).toBe("DELETE");
		expect(new URL(request.url).pathname).toBe(
			`/v1/me/deletion-blockers/${blocker.id}`,
		);
		expect(new URL(request.url).searchParams.get("archived")).toBe("true");
		expect(request.headers.get("x-csrf-token")).toBe(cookie);
		return Response.json({ code: "recent_sign_in_required" }, { status: 403 });
	});
	expect(
		await rejectionMessage(auth.deleteBlockingOrganization(blocker)),
	).toContain("Sign out and sign in again");
});

test("account writes send CSRF and put the link token or six-digit code only in the request body", async () => {
	const token = "b".repeat(64);
	const writes: [string, string, unknown][] = [];
	const auth = adapter(async (request) => {
		const { pathname: path, search } = new URL(request.url);
		expect(search).toBe("");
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
	await auth.requestEmailChange("  person@example.test ", "captcha-token");
	await auth.confirmEmailChange({ token });
	await auth.confirmEmailChange({ code: "012345" });
	await auth.deleteAccount();
	expect(writes).toEqual([
		["POST", "/v1/me/email/request", { email: "person@example.test" }],
		["POST", "/v1/me/email/confirm", { token }],
		["POST", "/v1/me/email/confirm", { code: "012345" }],
		["DELETE", "/v1/me", null],
	]);
});

test("email confirmation distinguishes invalid proofs, missing sessions and rate limits", async () => {
	const rejected = (status: number) =>
		adapter(() => Response.json({}, { status }));
	expect(
		await rejectionMessage(
			rejected(400).confirmEmailChange({ code: "123456" }),
		),
	).toContain("link or code is invalid or has expired");
	expect(
		await rejectionMessage(
			rejected(401).confirmEmailChange({ token: "c".repeat(64) }),
		),
	).toContain("browser where you requested the email change");
	expect(
		await rejectionMessage(
			rejected(429).confirmEmailChange({ code: "123456" }),
		),
	).toContain("Wait 15 minutes");
});

test("only a recent-sign-in rejection tells the user to sign out and use a new link", async () => {
	const denied = (code: string) =>
		adapter(() => Response.json({ code }, { status: 403 }));
	expect(
		await rejectionMessage(denied("recent_sign_in_required").deleteAccount()),
	).toContain("Sign out and sign in again");
	expect(
		await rejectionMessage(
			denied("recent_sign_in_required").requestEmailChange(
				account.email,
				"captcha-token",
			),
		),
	).toContain("within 10 minutes");
	expect(await rejectionMessage(denied("forbidden").deleteAccount())).toContain(
		"Refresh the page",
	);
	const conflict = adapter(() =>
		Response.json({ code: "conflict" }, { status: 409 }),
	);
	expect(
		await rejectionMessage(
			conflict.requestEmailChange(account.email, "captcha-token"),
		),
	).toContain("email change is already pending");
	expect(
		await rejectionMessage(conflict.confirmEmailChange({ code: "012345" })),
	).toContain("already belongs to an account");
	expect(await rejectionMessage(conflict.deleteAccount())).toContain(
		"Review your organizations",
	);
});

test("a rejected CAPTCHA asks for the check again instead of blaming the email address", async () => {
	const captchaFailed = adapter(() =>
		Response.json({ code: "captcha_failed" }, { status: 400 }),
	);
	const invalidEmail = adapter(() =>
		Response.json({ code: "invalid_input" }, { status: 400 }),
	);
	for (const request of [
		captchaFailed.requestSignIn(account.email, "spent"),
		captchaFailed.requestEmailChange(account.email, "spent"),
	]) {
		expect(await rejectionMessage(request)).toContain(
			"verification check failed or expired",
		);
	}
	expect(
		await rejectionMessage(invalidEmail.requestSignIn("nope", "token")),
	).toBe("Check the email address and try again.");
	const unavailable = adapter(() =>
		Response.json({ code: "unavailable" }, { status: 503 }),
	);
	expect(
		await rejectionMessage(unavailable.requestSignIn(account.email, "token")),
	).not.toContain("verification check");
});
