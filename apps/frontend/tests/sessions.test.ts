import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { createBackendClient } from "rust-backend-template-sdk";
import { AuthenticationError } from "../src/infrastructure/authentication";
import {
	changeSession,
	isSessionUnavailable,
	sessionList,
} from "../src/infrastructure/sessions";
import {
	WorkspaceHttpError,
	workspaceError,
} from "../src/infrastructure/workspaceResponse";

const origin = "https://workspace.example";
const headers = { Origin: origin, "x-csrf-token": "a".repeat(64) };
const first = "0199cf64-3983-790b-8f65-1c61039eb75c";
const last = "0199cf64-3983-790b-8f65-1c61039eb75d";

function wireSession(id: string, isCurrent = false) {
	return {
		id,
		is_current: isCurrent,
		device_label: isCurrent ? "Safari on iPad" : "Unknown device",
		country_code: isCurrent ? "JP" : null,
		created_at: "2026-11-29T10:00:00Z",
		last_seen_at: "2026-11-29T14:00:00Z",
		expires_at: "2026-12-06T10:00:00Z",
	};
}

function serve(response: (request: Request) => Response) {
	const client = createBackendClient(origin, () => headers["x-csrf-token"]);
	client.use({ onRequest: ({ request }) => response(request) });
	return client;
}

test("session pages advance by the final ID only after a full page and do not linger in cache", async () => {
	const fullPage = Array.from({ length: 50 }, (_, index) =>
		wireSession(
			`0199cf64-3983-790b-8f65-${String(index).padStart(12, "0")}`,
			index === 0,
		),
	);
	const paths: string[] = [];
	const client = serve((request) => {
		const url = new URL(request.url);
		paths.push(url.pathname + url.search);
		expect(request.cache).toBe("no-store");
		expect(request.redirect).toBe("error");
		return Response.json(paths.length === 1 ? fullPage : [wireSession(last)]);
	});
	const options = sessionList(client);
	expect(options.gcTime).toBe(0);
	const result = await new QueryClient().fetchInfiniteQuery({
		...options,
		pages: 3,
	});
	expect(paths).toEqual([
		"/v1/auth/sessions",
		`/v1/auth/sessions?after=${fullPage.at(-1)?.id}`,
	]);
	expect(result.pages[0]?.[0]).toEqual({
		id: fullPage[0]?.id ?? "",
		isCurrent: true,
		deviceLabel: "Safari on iPad",
		countryCode: "JP",
		createdAt: "2026-11-29T10:00:00Z",
		lastSeenAt: "2026-11-29T14:00:00Z",
		expiresAt: "2026-12-06T10:00:00Z",
	});
	expect(result.pages[1]?.[0]?.id).toBe(last);
	expect(result.pages[1]?.[0]?.isCurrent).toBe(false);
});

test("session availability distinguishes auth failures from transient server errors", async () => {
	for (const [status, unavailable] of [
		[401, true],
		[403, true],
		[503, false],
	] as const) {
		const client = serve(() => new Response(null, { status }));
		let failure: unknown;
		try {
			await new QueryClient().fetchInfiniteQuery(sessionList(client));
		} catch (error) {
			failure = error;
		}
		expect(isSessionUnavailable(failure)).toBe(unavailable);
	}
});

test("session reads reject malformed IDs and do not treat an error as an empty list", async () => {
	await expect(
		new QueryClient().fetchInfiniteQuery(
			sessionList(serve(() => Response.json(["not-a-session"]))),
		),
	).rejects.toBeInstanceOf(AuthenticationError);
	const unauthorized = new QueryClient().fetchInfiniteQuery(
		sessionList(serve(() => Response.json([], { status: 401 }))),
	);
	await expect(unauthorized).rejects.toBeInstanceOf(WorkspaceHttpError);
});

test("session changes send authenticated CSRF-protected POSTs to their exact targets", async () => {
	const paths: string[] = [];
	const client = serve((request) => {
		paths.push(new URL(request.url).pathname);
		expect(request.method).toBe("POST");
		expect(request.credentials).toBe("include");
		expect(request.headers.get("Origin")).toBe(origin);
		expect(request.headers.get("x-csrf-token")).toBe(headers["x-csrf-token"]);
		expect(request.redirect).toBe("error");
		return new Response(null, { status: 204 });
	});
	await changeSession(
		client,
		{
			kind: "revoke",
			id: first,
			isCurrent: false,
			deviceLabel: "Safari on iPad",
		},
		headers,
	);
	await changeSession(client, { kind: "revokeAll" }, headers);
	expect(paths).toEqual([
		`/v1/auth/sessions/${first}/revoke`,
		"/v1/auth/sessions/revoke-all",
	]);
});

test("revocation requires a confirmed 204 and keeps the response body out of errors", async () => {
	for (const [status, message] of [
		[200, "The service did not confirm the session request."],
		[401, "Your session has expired. Sign in again."],
		[403, "The security check failed."],
		[404, "This session is no longer available."],
		[503, "The service did not confirm the session request."],
	] as const) {
		const client = serve(() => new Response("private detail", { status }));
		const failure = await changeSession(
			client,
			{
				kind: "revoke",
				id: first,
				isCurrent: false,
				deviceLabel: "Safari on iPad",
			},
			headers,
		).then(
			() => undefined,
			(error: unknown) => error,
		);
		expect(failure).toBeInstanceOf(WorkspaceHttpError);
		expect(workspaceError(failure)).toContain(message);
	}
});
