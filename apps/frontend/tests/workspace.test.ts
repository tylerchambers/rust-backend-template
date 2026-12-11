import { expect, test } from "bun:test";
import { requestMessages } from "@repo/ui/lib/messages";
import { QueryClient } from "@tanstack/react-query";
import {
	type CustomerClient,
	createCustomerClient,
} from "rust-backend-template-sdk";
import { z } from "zod";
import { createAccountQueryClient } from "../src/application/accountSession";
import { workspaceName } from "../src/domain/workspace";
import {
	organizationDetail,
	organizationDetailKey,
	organizationList,
	organizationListKey,
} from "../src/infrastructure/organizations";
import {
	projectConflictDetail,
	projectDetail,
	projectList,
} from "../src/infrastructure/projects";
import {
	WorkspaceHttpError,
	workspaceError,
} from "../src/infrastructure/workspaceResponse";

const organizationId = "019d2fa2-99f8-7d09-87ba-12df307e99ed";
const projectId = "b340a05b-bcaf-4bcb-bfe2-e2300ccf32af";
const wireProject = {
	id: projectId,
	organization_id: organizationId,
	name: "Discovery",
	archived: false,
	version: 4,
};

function serve(read: (url: URL) => unknown): CustomerClient {
	const client = createCustomerClient({
		baseUrl: "https://workspace.test",
		csrfToken: () => "",
	});
	client.use({
		onRequest: ({ request }) => Response.json(read(new URL(request.url))),
	});
	return client;
}

test("project pages use the final ID as an exclusive cursor only after a full page", async () => {
	const page = Array.from({ length: 50 }, (_, index) => ({
		...wireProject,
		id: `b340a05b-bcaf-4bcb-bfe2-${String(index).padStart(12, "0")}`,
	}));
	const requests: URL[] = [];
	const client = serve((url) => {
		requests.push(url);
		return requests.length === 1 ? page : [wireProject];
	});
	const cache = new QueryClient();
	const data = await cache.fetchInfiniteQuery({
		...projectList(client, organizationId),
		pages: 3,
	});
	expect(requests.map((url) => `${url.pathname}${url.search}`)).toEqual([
		`/v1/organizations/${organizationId}/projects`,
		`/v1/organizations/${organizationId}/projects?after=b340a05b-bcaf-4bcb-bfe2-000000000049`,
	]);
	expect(data.pages[1]).toEqual([
		{
			id: projectId,
			organizationId,
			name: "Discovery",
			archived: false,
			version: 4,
		},
	]);
});

test("project reads never admit a row from a different organization", async () => {
	const cache = new QueryClient();
	const client = serve(() => [
		{ ...wireProject, organization_id: "a1edf503-a64e-4f79-abdd-3769ca5ea4b2" },
	]);
	await expect(
		cache.fetchInfiniteQuery(projectList(client, organizationId)),
	).rejects.toThrow(z.ZodError);
});

test("the authoritative conflict read rejects mismatched IDs and unsafe edit versions", async () => {
	for (const response of [
		{ ...wireProject, id: organizationId },
		{ ...wireProject, version: Number.MAX_SAFE_INTEGER + 1 },
	]) {
		const cache = new QueryClient();
		await expect(
			cache.fetchQuery(
				projectDetail(
					serve(() => response),
					organizationId,
					projectId,
				),
			),
		).rejects.toThrow(z.ZodError);
	}
});

test("names count Unicode code points and reject controls and blank text", () => {
	const character = "\u{10400}";
	expect(workspaceName.safeParse(character.repeat(120)).success).toBe(true);
	for (const name of [character.repeat(121), " \t ", "name\u0080", ""]) {
		expect(workspaceName.safeParse(name).success).toBe(false);
	}
});

test("organization and project queries disable caching, reject redirects, and isolate conflict reloads", async () => {
	const seen: {
		path: string;
		cache: RequestCache;
		redirect: RequestRedirect;
	}[] = [];
	const client = createCustomerClient({
		baseUrl: "https://workspace.test",
		csrfToken: () => "",
	});
	client.use({
		onRequest: ({ request }) => {
			seen.push({
				path: new URL(request.url).pathname,
				cache: request.cache,
				redirect: request.redirect,
			});
			if (request.url.endsWith("/v1/organizations")) {
				return Response.json([
					{ id: organizationId, name: "Org", is_admin: true },
				]);
			}
			if (request.url.endsWith(`/v1/organizations/${organizationId}`)) {
				return Response.json({
					id: organizationId,
					name: "Org",
					is_admin: true,
					can_leave: false,
				});
			}
			if (request.url.endsWith("/projects")) {
				return Response.json([wireProject]);
			}
			return Response.json(wireProject);
		},
	});
	const orgOptions = organizationList(client);
	const orgDetailOptions = organizationDetail(client, organizationId);
	const listOptions = projectList(client, organizationId);
	const detailOptions = projectDetail(client, organizationId, projectId);
	const conflictOptions = projectConflictDetail(
		client,
		organizationId,
		projectId,
		4,
	);
	expect(orgOptions.gcTime).toBe(0);
	expect(orgDetailOptions.gcTime).toBe(0);
	expect(listOptions.gcTime).toBe(0);
	expect(detailOptions.gcTime).toBe(0);
	expect(conflictOptions.gcTime).toBe(0);
	expect(conflictOptions.queryKey).not.toEqual(detailOptions.queryKey);

	const cache = new QueryClient();
	await cache.fetchInfiniteQuery(orgOptions);
	expect(await cache.fetchQuery(orgDetailOptions)).toEqual({
		id: organizationId,
		name: "Org",
		isAdmin: true,
		canLeave: false,
	});
	await cache.fetchInfiniteQuery(listOptions);
	await cache.fetchQuery(detailOptions);
	await cache.fetchQuery(conflictOptions);
	for (const entry of seen) {
		expect(entry.cache).toBe("no-store");
		expect(entry.redirect).toBe("error");
	}

	const mismatchedOrg = serve(() => ({
		id: projectId,
		name: "Wrong org",
		is_admin: true,
		can_leave: true,
	}));
	await expect(
		new QueryClient().fetchQuery(
			organizationDetail(mismatchedOrg, organizationId),
		),
	).rejects.toThrow(z.ZodError);
});

test("account query client disables focus refetching and invalidates organizations on org-scoped 403", async () => {
	const cache = createAccountQueryClient({ queries: { retry: false } });
	expect(cache.getDefaultOptions().queries?.refetchOnWindowFocus).toBe(false);
	cache.setQueryData(organizationListKey, {
		pages: [[{ id: organizationId, name: "Org", isAdmin: true }]],
		pageParams: [""],
	});
	cache.setQueryData(organizationDetailKey(organizationId), {
		id: organizationId,
		name: "Org",
		isAdmin: true,
	});
	const forbiddenClient = createCustomerClient({
		baseUrl: "https://workspace.test",
		csrfToken: () => "",
	});
	forbiddenClient.use({
		onRequest: () => new Response(null, { status: 403 }),
	});
	await expect(
		cache.fetchQuery(projectDetail(forbiddenClient, organizationId, projectId)),
	).rejects.toThrow();
	expect(cache.getQueryState(organizationListKey)?.isInvalidated).toBe(true);
	expect(
		cache.getQueryState(organizationDetailKey(organizationId))?.isInvalidated,
	).toBe(true);
});

test("operation copy overrides its statuses and its fallback never masks standard copy", () => {
	const copy = {
		404: "This session is no longer available.",
		fallback: "Not confirmed.",
	};
	const message = (status: number) =>
		workspaceError(new WorkspaceHttpError(status, copy));
	expect(message(404)).toBe("This session is no longer available.");
	expect(message(401)).toBe(requestMessages.expired);
	expect(message(429)).toBe(requestMessages.rateLimited);
	expect(message(503)).toBe("Not confirmed.");
	expect(workspaceError(new WorkspaceHttpError(503))).toBe(
		requestMessages.failed,
	);
	expect(workspaceError(new TypeError("fetch failed"))).toBe(
		requestMessages.unreachable,
	);
});
