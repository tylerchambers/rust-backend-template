import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { createCustomerClient } from "rust-backend-template-sdk";
import { applyOrganizationChange } from "../src/application/organizationLifecycle";
import {
	invitationListKey,
	receivedInvitationsKey,
} from "../src/infrastructure/invitations";
import { memberListKey } from "../src/infrastructure/members";
import { notificationPrefix } from "../src/infrastructure/notifications";
import {
	organizationDetailKey,
	organizationListKey,
} from "../src/infrastructure/organizations";
import {
	projectDetailKey,
	projectListKey,
} from "../src/infrastructure/projects";
import { workspaceError } from "../src/infrastructure/workspaceResponse";

const org = "b340a05b-bcaf-4bcb-bfe2-e2300ccf32af";
const other = "019d2fa2-99f8-7d09-87ba-12df307e99ed";
const header = {
	Origin: "https://workspace.test",
	"x-csrf-token": "a".repeat(64),
};

function respond(status: number) {
	const requests: { method: string; path: string; body: unknown }[] = [];
	const client = createCustomerClient(
		header.Origin,
		() => header["x-csrf-token"],
	);
	client.use({
		onRequest: async ({ request }) => {
			expect(request.headers.get("Origin")).toBe(header.Origin);
			expect(request.headers.get("x-csrf-token")).toBe(header["x-csrf-token"]);
			expect(request.redirect).toBe("error");
			requests.push({
				method: request.method,
				path: new URL(request.url).pathname,
				body: request.body ? await request.json() : null,
			});
			return new Response(null, { status });
		},
	});
	return { client, requests };
}

const detail = organizationDetailKey(org);
const contents = [
	detail,
	memberListKey(org),
	invitationListKey(org),
	projectListKey(org),
	projectDetailKey(org, org),
];
const lists = [
	[...organizationListKey, false],
	[...organizationListKey, true],
	[...receivedInvitationsKey, "member@example.test"],
	[...notificationPrefix, "member@example.test", "active-count"],
];

function seededCache(): QueryClient {
	const cache = new QueryClient();
	for (const queryKey of [...contents, ...lists, organizationDetailKey(other)])
		cache.setQueryData(queryKey, "existing");
	return cache;
}

test("rename refreshes the detail and organization names in lists and inboxes", async () => {
	const { client, requests } = respond(204);
	const cache = seededCache();
	await applyOrganizationChange(
		client,
		cache,
		org,
		{ kind: "rename", name: "Renamed" },
		header,
	);
	expect(requests).toEqual([
		{
			method: "PATCH",
			path: `/v1/organizations/${org}`,
			body: { name: "Renamed" },
		},
	]);
	for (const key of [detail, ...lists])
		expect(cache.getQueryState(key)?.isInvalidated).toBe(true);
	expect(cache.getQueryState(organizationDetailKey(other))?.isInvalidated).toBe(
		false,
	);
});

for (const kind of ["leave", "archive", "restore"] as const) {
	test(`${kind} clears cached tenant data after success without targeting another user`, async () => {
		const { client, requests } = respond(204);
		const cache = seededCache();
		await applyOrganizationChange(client, cache, org, { kind }, header);
		expect(requests).toEqual([
			{
				method: "POST",
				path: `/v1/organizations/${org}/${kind}`,
				body: null,
			},
		]);
		for (const key of contents) expect(cache.getQueryData(key)).toBeUndefined();
		for (const key of lists)
			expect(cache.getQueryState(key)?.isInvalidated).toBe(true);
		expect(cache.getQueryData(organizationDetailKey(other))).toBe("existing");
	});
}

test("last-admin conflict explains the rule without discarding organization state", async () => {
	const { client } = respond(409);
	const cache = seededCache();
	const error = await applyOrganizationChange(
		client,
		cache,
		org,
		{ kind: "leave" },
		header,
	).then(
		() => null,
		(cause: unknown) => cause,
	);
	expect(workspaceError(error)).toBe(
		"You can’t leave because you’re the only active administrator. Invite or promote another member to admin first.",
	);
	for (const key of contents) expect(cache.getQueryData(key)).toBe("existing");
	for (const key of lists)
		expect(cache.getQueryState(key)?.isInvalidated).toBe(false);
});
