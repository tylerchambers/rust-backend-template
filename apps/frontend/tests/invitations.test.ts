import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { createBackendClient } from "rust-backend-template-sdk";
import { z } from "zod";
import {
	canRevokeInvitation,
	parseInvitationFragment,
	reviewInvitation,
} from "../src/domain/team";
import {
	acceptInvitation,
	createInvitation,
	declineInvitation,
	invitationList,
	receivedInvitations,
	revokeInvitation,
} from "../src/infrastructure/invitations";
import {
	WorkspaceHttpError,
	workspaceError,
} from "../src/infrastructure/workspaceResponse";

const org = "019d2fa2-99f8-7d09-87ba-12df307e99ed";
const origin = "https://workspace.test";
const header = { Origin: origin, "x-csrf-token": "csrf-value" };
const row = {
	id: "b340a05b-bcaf-4bcb-bfe2-e2300ccf32af",
	email: "person@localhost",
	is_admin: false,
	status: "pending",
	expires_at: "2026-11-27T00:00:00Z",
};

function serve(handler: (request: Request) => Response | Promise<Response>) {
	const client = createBackendClient(origin, () => header["x-csrf-token"]);
	client.use({ onRequest: ({ request }) => handler(request) });
	return client;
}

test("only pending invitations can be revoked", () => {
	expect(canRevokeInvitation("pending")).toBe(true);
	for (const status of [
		"accepted",
		"expired",
		"revoked",
		"declined",
	] as const) {
		expect(canRevokeInvitation(status)).toBe(false);
	}
});

test("recipient addresses normalize without requiring a public domain suffix", () => {
	expect(reviewInvitation(" Alice+tag@LOCALHOST ", true)).toEqual({
		status: "ready",
		draft: { email: "alice+tag@localhost", isAdmin: true },
	});
	for (const email of [
		"a..b@localhost",
		"a@-bad.test",
		"é@localhost",
		'"a"@localhost',
	]) {
		expect(reviewInvitation(email, false)).toEqual({
			status: "invalid-email",
		});
	}
});

test("history follows the exclusive invitation cursor and validates status and expiry", async () => {
	const page = Array.from({ length: 50 }, (_, i) => ({
		...row,
		id: `b340a05b-bcaf-4bcb-bfe2-${String(i).padStart(12, "0")}`,
	}));
	const paths: string[] = [];
	const client = serve((request) => {
		const url = new URL(request.url);
		paths.push(`${url.pathname}${url.search}`);
		return Response.json(paths.length === 1 ? page : [row]);
	});
	const cache = new QueryClient();
	const history = await cache.fetchInfiniteQuery({
		...invitationList(client, org),
		pages: 3,
	});
	expect(paths).toEqual([
		`/v1/organizations/${org}/invitations`,
		`/v1/organizations/${org}/invitations?after=${page.at(-1)?.id}`,
	]);
	expect(history.pages[1]).toEqual([
		{
			id: row.id,
			email: row.email,
			isAdmin: false,
			status: "pending",
			expiresAt: row.expires_at,
		},
	]);
	for (const invalid of [
		{ status: "unknown" },
		{ expires_at: "never" },
		{ is_admin: "false" },
	]) {
		const bad = serve(() => Response.json([{ ...row, ...invalid }]));
		await expect(
			new QueryClient().fetchInfiniteQuery(invitationList(bad, org)),
		).rejects.toThrow(z.ZodError);
	}
});

test("create sends the recipient and admin flag; revoke is a protected bodyless POST", async () => {
	const requests: { path: string; body: unknown }[] = [];
	const client = serve(async (request) => {
		expect(request.method).toBe("POST");
		expect(request.redirect).toBe("error");
		expect(request.headers.get("Origin")).toBe(origin);
		expect(request.headers.get("x-csrf-token")).toBe(header["x-csrf-token"]);
		requests.push({
			path: new URL(request.url).pathname,
			body: request.body === null ? null : await request.json(),
		});
		return requests.length === 1
			? Response.json({ id: row.id }, { status: 201 })
			: new Response(null, { status: 204 });
	});
	const draft = { email: row.email, isAdmin: true };
	await createInvitation(client, org, draft, header);
	await revokeInvitation(client, org, row.id, header);
	await declineInvitation(client, row.id, header);
	expect(requests).toEqual([
		{
			path: `/v1/organizations/${org}/invitations`,
			body: { email: row.email, is_admin: true },
		},
		{
			path: `/v1/organizations/${org}/invitations/${row.id}/revoke`,
			body: null,
		},
		{
			path: `/v1/me/invitations/${row.id}/decline`,
			body: null,
		},
	]);
});

test("invitation fragment parsing requires valid UUIDs and a non-blank token", () => {
	const token = "f".repeat(64);
	expect(
		parseInvitationFragment(
			`${org.toUpperCase()}:${row.id.toUpperCase()}:${token}`,
		),
	).toEqual({
		organizationId: org,
		invitationId: row.id,
		token,
	});
	for (const bad of [
		"",
		"not-enough:parts",
		`not-a-uuid:${row.id}:${token}`,
		`${org}:not-a-uuid:${token}`,
		`${org}:${row.id}:`,
		`${org}:${row.id}:has space`,
		`${org}:${row.id}:${token}:extra`,
	]) {
		expect(parseInvitationFragment(bad)).toBeNull();
	}
});

test("acceptInvitation sends the token and maps 401, 403, 429, and server errors distinctly", async () => {
	const token = "c".repeat(64);
	const link = { organizationId: org, invitationId: row.id, token };
	const accepted = serve(async (request) => {
		expect(request.method).toBe("POST");
		expect(request.redirect).toBe("error");
		expect(new URL(request.url).pathname).toBe(
			`/v1/organizations/${org}/invitations/${row.id}/accept`,
		);
		expect(await request.json()).toEqual({ token });
		return new Response(null, { status: 204 });
	});
	await acceptInvitation(accepted, link, header);

	for (const [status, expected] of [
		[401, "Sign in with the invited email address"],
		[403, "no longer available or belongs to a different email address"],
		[429, "Too many requests"],
		[503, "could not be accepted"],
	] as const) {
		const failing = serve(() => new Response("private", { status }));
		const failure = await acceptInvitation(failing, link, header).then(
			() => undefined,
			(error: unknown) => error,
		);
		expect(failure).toBeInstanceOf(WorkspaceHttpError);
		expect(workspaceError(failure)).toContain(expected);
	}
});

test("inbox pages use the last offer ID, not an organization or mailbox supplied by the caller", async () => {
	const offer = {
		id: row.id,
		organization_id: org,
		organization_name: "Example",
		is_admin: true,
		expires_at: row.expires_at,
	};
	const first = Array.from({ length: 50 }, (_, i) => ({
		...offer,
		id: `b340a05b-bcaf-4bcb-bfe2-${String(i).padStart(12, "0")}`,
	}));
	const paths: string[] = [];
	const client = serve((request) => {
		const url = new URL(request.url);
		paths.push(url.pathname + url.search);
		return Response.json(paths.length === 1 ? first : [offer]);
	});
	const result = await new QueryClient().fetchInfiniteQuery({
		...receivedInvitations(client),
		pages: 3,
	});
	expect(paths).toEqual([
		"/v1/me/invitations",
		`/v1/me/invitations?after=${first.at(-1)?.id}`,
	]);
	expect(result.pages[1]).toEqual([
		{
			id: row.id,
			organizationId: org,
			organizationName: "Example",
			isAdmin: true,
			expiresAt: row.expires_at,
		},
	]);
});
