import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { createCustomerClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { respondToInvitation } from "../src/application/teamManagement";
import {
	activeNotificationCount,
	dismissNotification,
	notificationList,
} from "../src/infrastructure/notifications";

const org = "019d2fa2-99f8-7d09-87ba-12df307e99ed";
const id = "b340a05b-bcaf-4bcb-bfe2-e2300ccf32af";
const recipient = "5ba7b810-9dad-11d1-80b4-00c04fd430c8";
const origin = "https://notifications.test";
const mailbox = "recipient@example.test";
const header = { Origin: origin, "x-csrf-token": "csrf-value" };
const projectCreated = {
	id,
	organization_id: org,
	organization_name: null,
	kind: "project.created",
	audience: "organization",
	recipient_user_id: null,
	actor_id: id,
	subject_id: id,
	payload: { project_name: "Launch" },
	state: "unread",
	occurred_at: "2026-12-09T10:11:12Z",
};
const invitationAccepted = {
	...projectCreated,
	id: recipient,
	organization_name: "Example",
	kind: "invitation.accepted",
	audience: "user",
	recipient_user_id: recipient,
	payload: { invitee_email: "person@example.test", is_admin: true },
	state: "read",
};
const invitationReceived = {
	...projectCreated,
	organization_name: "Example",
	kind: "invitation.received",
	audience: "mailbox",
	payload: { inviter_name: "sender@example.test" },
};

function serve(handler: (request: Request) => Response | Promise<Response>) {
	const client = createCustomerClient(origin, () => header["x-csrf-token"]);
	client.use({ onRequest: ({ request }) => handler(request) });
	return client;
}

test("notification rows transform transport names and event payloads", async () => {
	const client = serve(() =>
		Response.json([projectCreated, invitationAccepted, invitationReceived]),
	);
	const result = await new QueryClient().fetchInfiniteQuery(
		notificationList(client, mailbox),
	);
	expect(result.pages).toEqual([
		[
			{
				id,
				organizationId: org,
				organizationName: null,
				kind: "project.created",
				audience: "organization",
				recipientUserId: null,
				actorId: id,
				subjectId: id,
				payload: { projectName: "Launch" },
				state: "unread",
				occurredAt: projectCreated.occurred_at,
			},
			{
				id: recipient,
				organizationId: org,
				organizationName: "Example",
				kind: "invitation.accepted",
				audience: "user",
				recipientUserId: recipient,
				actorId: id,
				subjectId: id,
				payload: {
					inviteeEmail: "person@example.test",
					isAdmin: true,
				},
				state: "read",
				occurredAt: projectCreated.occurred_at,
			},
			{
				id,
				organizationId: org,
				organizationName: "Example",
				kind: "invitation.received",
				audience: "mailbox",
				recipientUserId: null,
				actorId: id,
				subjectId: id,
				payload: { inviterName: "sender@example.test" },
				state: "unread",
				occurredAt: projectCreated.occurred_at,
			},
		],
	]);
});

test("dismissed invitations distinguish a hidden pending offer from a recorded decision", async () => {
	const pending = { ...invitationReceived, state: "dismissed" };
	const decided = {
		...pending,
		audience: "user",
		recipient_user_id: recipient,
	};
	const rows = [
		pending,
		...["accepted", "declined"].map((outcome) => ({
			...decided,
			payload: { ...decided.payload, outcome },
		})),
	];
	const { pages } = await new QueryClient().fetchInfiniteQuery(
		notificationList(
			serve(() => Response.json(rows)),
			mailbox,
			"dismissed",
		),
	);
	expect(
		pages[0]?.map((row) => [
			row.audience,
			row.recipientUserId,
			row.kind === "invitation.received" && row.audience === "user"
				? row.payload.outcome
				: null,
		]),
	).toEqual([
		["mailbox", null, null],
		["user", recipient, "accepted"],
		["user", recipient, "declined"],
	]);
});

test("paging preserves the boundary timestamp's full precision and ID", async () => {
	const page = Array.from({ length: 50 }, (_, index) => ({
		...projectCreated,
		occurred_at: "2026-12-09T10:11:12.123456Z",
		id: `b340a05b-bcaf-4bcb-bfe2-${String(index).padStart(12, "0")}`,
	}));
	const requests: [string | null, string | null][] = [];
	const client = serve((request) => {
		expect(request.cache).toBe("no-store");
		expect(request.redirect).toBe("error");
		const url = new URL(request.url);
		expect(url.pathname).toBe("/v1/me/notifications");
		const filter = url.searchParams.get("filter");
		const after = url.searchParams.get("after");
		requests.push([filter, after]);
		if (filter === "active" && !after) return Response.json(page);
		if (filter === "dismissed") {
			return Response.json([{ ...projectCreated, state: "dismissed" }]);
		}
		return Response.json([]);
	});
	await new QueryClient().fetchInfiniteQuery({
		...notificationList(client, mailbox),
		pages: 3,
	});
	await new QueryClient().fetchInfiniteQuery(
		notificationList(client, mailbox, "dismissed"),
	);
	await new QueryClient().fetchInfiniteQuery(
		notificationList(client, mailbox, "all"),
	);
	expect(requests).toEqual([
		["active", null],
		["active", `2026-12-09T10:11:12.123456Z,${page.at(-1)?.id}`],
		["dismissed", null],
		["all", null],
	]);
});

test("notification pages reject filter-inconsistent, cross-kind, and malformed rows", async () => {
	for (const [filter, state] of [
		["active", "dismissed"],
		["dismissed", "unread"],
	] as const) {
		const client = serve(() => Response.json([{ ...projectCreated, state }]));
		await expect(
			new QueryClient().fetchInfiniteQuery(
				notificationList(client, mailbox, filter),
			),
		).rejects.toThrow(z.ZodError);
	}

	const all = serve(() =>
		Response.json([
			projectCreated,
			{ ...invitationAccepted, state: "dismissed" },
		]),
	);
	const result = await new QueryClient().fetchInfiniteQuery(
		notificationList(all, mailbox, "all"),
	);
	expect(result.pages[0]?.map((row) => row.state)).toEqual([
		"unread",
		"dismissed",
	]);

	for (const invalid of [
		{
			kind: "project.created",
			payload: { invitee_email: "person@example.test", is_admin: false },
		},
		{ kind: "invitation.accepted", payload: { project_name: "Launch" } },
		{ kind: "project.created", payload: { project_name: 7 } },
		{
			kind: "invitation.accepted",
			payload: { invitee_email: "person@example.test", is_admin: "true" },
		},
	]) {
		const client = serve(() =>
			Response.json([{ ...projectCreated, ...invalid }]),
		);
		await expect(
			new QueryClient().fetchInfiniteQuery(notificationList(client, mailbox)),
		).rejects.toThrow(z.ZodError);
	}
});

test("active count returns a nonnegative safe integer and rejects invalid counts", async () => {
	const client = serve((request) => {
		expect(new URL(request.url).pathname).toBe(
			"/v1/me/notifications/active-count",
		);
		expect(request.cache).toBe("no-store");
		expect(request.redirect).toBe("error");
		return Response.json({ count: 7 });
	});
	await expect(
		new QueryClient().fetchQuery(activeNotificationCount(client, mailbox)),
	).resolves.toBe(7);

	for (const count of [-1, 1.5, Number.MAX_SAFE_INTEGER + 1, "7"]) {
		const invalid = serve(() => Response.json({ count }));
		await expect(
			new QueryClient().fetchQuery(activeNotificationCount(invalid, mailbox)),
		).rejects.toThrow(z.ZodError);
	}
});

test("dismissal is a protected bodyless POST returning void", async () => {
	const client = serve(async (request) => {
		expect(request.method).toBe("POST");
		expect(request.redirect).toBe("error");
		expect(new URL(request.url).pathname).toBe(
			`/v1/me/notifications/${id}/dismiss`,
		);
		expect(request.headers.get("Origin")).toBe(origin);
		expect(request.headers.get("x-csrf-token")).toBe(header["x-csrf-token"]);
		expect(request.body).toBeNull();
		return new Response(null, { status: 204 });
	});
	await expect(
		dismissNotification(client, id, header),
	).resolves.toBeUndefined();
});

test("declining refreshes an open notification list without exposing it to another mailbox", async () => {
	let pending = true;
	const client = serve((request) => {
		if (new URL(request.url).pathname === `/v1/me/invitations/${id}/decline`) {
			pending = false;
			return new Response(null, { status: 204 });
		}
		return Response.json(pending ? [invitationReceived] : []);
	});
	const cache = new QueryClient();
	const inbox = {
		...notificationList(client, mailbox),
		staleTime: Infinity,
		gcTime: Infinity,
	};
	expect((await cache.fetchInfiniteQuery(inbox)).pages[0]?.[0]?.kind).toBe(
		"invitation.received",
	);
	const empty = serve(() => Response.json([]));
	const other = await cache.fetchInfiniteQuery({
		...notificationList(empty, "other@example.test"),
		staleTime: Infinity,
	});
	expect(other.pages).toEqual([[]]);
	await respondToInvitation(
		client,
		cache,
		"decline",
		{ id, organizationId: org },
		header,
	);
	expect((await cache.fetchInfiniteQuery(inbox)).pages).toEqual([[]]);
});
