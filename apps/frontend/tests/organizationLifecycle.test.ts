import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { createBackendClient } from "rust-backend-template-sdk";
import { applyOrganizationChange } from "../src/application/organizationLifecycle";
import { auditEventsKey } from "../src/infrastructure/audit";
import {
	invitationListKey,
	receivedInvitationsKey,
} from "../src/infrastructure/invitations";
import { memberListKey } from "../src/infrastructure/members";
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
	const client = createBackendClient(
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
	auditEventsKey(org),
	projectListKey(org),
	projectDetailKey(org, org),
];
const lists = [organizationListKey, receivedInvitationsKey];

function seededCache(): QueryClient {
	const cache = new QueryClient();
	for (const queryKey of [...contents, ...lists, organizationDetailKey(other)])
		cache.setQueryData(queryKey, "existing");
	return cache;
}

test("rename submits the new name and refreshes organization and invitation labels and audit history", async () => {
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
	for (const key of [detail, auditEventsKey(org), ...lists])
		expect(cache.getQueryState(key)?.isInvalidated).toBe(true);
	expect(cache.getQueryState(organizationDetailKey(other))?.isInvalidated).toBe(
		false,
	);
});

for (const kind of ["leave", "delete"] as const) {
	test(`${kind} clears cached tenant data after success without targeting another user`, async () => {
		const { client, requests } = respond(204);
		const cache = seededCache();
		await applyOrganizationChange(client, cache, org, { kind }, header);
		expect(requests).toEqual([
			{
				method: kind === "leave" ? "POST" : "DELETE",
				path: `/v1/organizations/${org}${kind === "leave" ? "/leave" : ""}`,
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
	expect(cache.getQueryState(organizationListKey)?.isInvalidated).toBe(false);
});
