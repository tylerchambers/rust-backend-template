import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { createCustomerClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { respondToInvitation } from "../src/application/teamManagement";
import { canRevokeInvitation, reviewInvitation } from "../src/domain/team";
import {
	acceptInvitation,
	createInvitation,
	declineInvitation,
	invitationList,
	receivedInvitations,
	revokeInvitation,
} from "../src/infrastructure/invitations";
import { activeNotificationCount } from "../src/infrastructure/notifications";
import { organizationList } from "../src/infrastructure/organizations";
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
	const client = createCustomerClient(origin, () => header["x-csrf-token"]);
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

test("recipient decisions send only the invitation ID in a protected bodyless POST", async () => {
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
	await acceptInvitation(client, row.id, header);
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
		{ path: `/v1/me/invitations/${row.id}/accept`, body: null },
	]);
});

test("a rejected Join exposes only a public error message", async () => {
	const failing = serve(() => new Response("private details", { status: 404 }));
	const failure = await acceptInvitation(failing, row.id, header).catch(
		(error: unknown) => error,
	);
	expect(failure).toBeInstanceOf(WorkspaceHttpError);
	expect(workspaceError(failure)).toBe(
		"This item no longer exists or is not available to you.",
	);
});

test("inbox pages use the last offer ID, not an organization or mailbox supplied by the caller", async () => {
	const offer = {
		id: row.id,
		organization_id: org,
		organization_name: "Example",
		inviter_name: "Alex",
		work_sso_required: true,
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
		...receivedInvitations(client, row.email),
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
			inviterName: "Alex",
			workSsoRequired: true,
			isAdmin: true,
			expiresAt: row.expires_at,
		},
	]);
});

test("a verified mailbox change cannot reuse a fresh invitation page or badge count", async () => {
	const cache = new QueryClient();
	const oldMailbox = "old@example.test";
	const newMailbox = "new@example.test";
	const old = serve((request) =>
		Response.json(
			new URL(request.url).pathname.endsWith("/active-count")
				? { count: 67 }
				: [
						{
							id: row.id,
							organization_id: org,
							organization_name: "Private organization",
							inviter_name: "Alex",
							work_sso_required: false,
							is_admin: false,
							expires_at: row.expires_at,
						},
					],
		),
	);
	const current = serve((request) =>
		Response.json(
			new URL(request.url).pathname.endsWith("/active-count")
				? { count: 0 }
				: [],
		),
	);
	expect(
		await cache.fetchQuery({
			...activeNotificationCount(old, oldMailbox),
			gcTime: Infinity,
			staleTime: Infinity,
		}),
	).toBe(67);
	await cache.fetchInfiniteQuery({
		...receivedInvitations(old, oldMailbox),
		staleTime: Infinity,
	});
	expect(
		await cache.fetchQuery({
			...activeNotificationCount(current, newMailbox),
			staleTime: Infinity,
		}),
	).toBe(0);
	const inbox = await cache.fetchInfiniteQuery({
		...receivedInvitations(current, newMailbox),
		staleTime: Infinity,
	});
	expect(inbox.pages).toEqual([[]]);
});

test("joining refreshes the badge and makes the new organization available without another sign-in", async () => {
	let pending = true;
	const client = serve((request) => {
		switch (new URL(request.url).pathname) {
			case "/v1/me/notifications/active-count":
				return Response.json({ count: pending ? 1 : 0 });
			case "/v1/organizations":
				return Response.json(
					pending
						? []
						: [
								{
									id: org,
									name: "Example",
									is_admin: true,
									work_sso_required: false,
								},
							],
				);
			case `/v1/me/invitations/${row.id}/accept`:
				pending = false;
				return new Response(null, { status: 204 });
			default:
				throw new Error(`Unexpected route: ${request.url}`);
		}
	});
	const cache = new QueryClient();
	const badge = {
		...activeNotificationCount(client, row.email),
		gcTime: Infinity,
		staleTime: Infinity,
	};
	const organizations = {
		...organizationList(client),
		gcTime: Infinity,
		staleTime: Infinity,
	};
	expect(await cache.fetchQuery(badge)).toBe(1);
	expect((await cache.fetchInfiniteQuery(organizations)).pages).toEqual([[]]);
	await respondToInvitation(
		client,
		cache,
		"join",
		{ id: row.id, organizationId: org },
		header,
	);
	expect(await cache.fetchQuery(badge)).toBe(0);
	expect((await cache.fetchInfiniteQuery(organizations)).pages).toEqual([
		[{ id: org, name: "Example", isAdmin: true, workSsoRequired: false }],
	]);
});
