import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { createBackendClient } from "rust-backend-template-sdk";
import {
	applyOrganizationCreation,
	applyProjectChange,
	applyProjectCreation,
	applyProjectRename,
} from "../src/application/projectLifecycle";
import { auditEventsKey } from "../src/infrastructure/audit";
import { organizationListKey } from "../src/infrastructure/organizations";
import {
	type Project,
	projectDetailKey,
	projectListKey,
	projectSearchPrefix,
} from "../src/infrastructure/projects";

const org = "019d2fa2-99f8-7d09-87ba-12df307e99ed";
const otherOrg = "b340a05b-bcaf-4bcb-bfe2-e2300ccf32af";
const id = "c1f6f1d5-3b0e-7d5b-9a4b-1f0c8e2a4b6d";
const origin = "https://projects.test";
const csrfToken = "csrf-token";

// Project writes read the browser's origin and CSRF cookie through writeHeaders.
Object.defineProperty(globalThis, "window", {
	value: { location: { origin } },
	configurable: true,
});
Object.defineProperty(globalThis, "document", {
	value: { cookie: `__Host-csrf=${csrfToken}` },
	configurable: true,
});

type Write = { method: string; path: string; body: unknown };

function respond(handler: (method: string) => Response) {
	const writes: Write[] = [];
	const client = createBackendClient(origin, () => csrfToken);
	client.use({
		onRequest: async ({ request }) => {
			expect(request.headers.get("Origin")).toBe(origin);
			expect(request.headers.get("x-csrf-token")).toBe("csrf-token");
			expect(request.redirect).toBe("error");
			writes.push({
				method: request.method,
				path: new URL(request.url).pathname,
				body: request.body ? await request.json() : null,
			});
			return handler(request.method);
		},
	});
	return { client, writes };
}

function project(name: string, version: number): Project {
	return { organizationId: org, id, name, archived: false, version };
}

function json({ name, version, archived }: Project): Response {
	return Response.json({
		id,
		organization_id: org,
		name,
		version,
		archived,
	});
}

function seededCache(base: Project): QueryClient {
	const cache = new QueryClient();
	cache.setQueryData(projectDetailKey(org, id), base);
	cache.setQueryData(projectListKey(org), {
		pages: [[base]],
		pageParams: [""],
	});
	cache.setQueryData([...projectSearchPrefix(org), "Build"], "existing");
	cache.setQueryData(projectListKey(otherOrg), "existing");
	return cache;
}

test("creating a project posts its name and invalidates the project list", async () => {
	const { client, writes } = respond(() => json(project("Alpha", 1)));
	const cache = seededCache(project("Alpha", 1));
	cache.setQueryData(projectListKey(otherOrg), "existing");
	await applyProjectCreation(client, cache, org, "Alpha");
	expect(writes).toEqual([
		{
			method: "POST",
			path: `/v1/organizations/${org}/projects`,
			body: { name: "Alpha" },
		},
	]);
	expect(cache.getQueryState(projectListKey(org))?.isInvalidated).toBe(true);
	expect(
		cache.getQueryState([...projectSearchPrefix(org), "Build"])?.isInvalidated,
	).toBe(true);
	expect(cache.getQueryState(projectListKey(otherOrg))?.isInvalidated).toBe(
		false,
	);
});

test("renaming merges the returned version into detail and loaded list pages", async () => {
	const { client, writes } = respond(() => json(project("Renamed", 8)));
	const cache = seededCache(project("Original", 7));
	const searchKey = [...projectSearchPrefix(org), "Build"];
	await applyProjectRename(
		client,
		cache,
		{ organizationId: org, id, version: 7 },
		"Renamed",
	);
	expect(writes).toEqual([
		{
			method: "PATCH",
			path: `/v1/organizations/${org}/projects/${id}`,
			body: { name: "Renamed", version: 7 },
		},
	]);
	expect(cache.getQueryData(projectDetailKey(org, id))).toEqual(
		project("Renamed", 8),
	);
	const list = cache.getQueryData(projectListKey(org)) as {
		pages: Project[][];
	};
	expect(list.pages).toEqual([[project("Renamed", 8)]]);
	expect(cache.getQueryState(searchKey)?.isInvalidated).toBe(true);
});

test("a rename response older than the cached project does not downgrade it", async () => {
	const { client } = respond(() => json(project("Stale", 6)));
	const cache = seededCache(project("Fresh", 9));
	await applyProjectRename(
		client,
		cache,
		{ organizationId: org, id, version: 5 },
		"Stale",
	);
	expect(cache.getQueryData(projectDetailKey(org, id))).toEqual(
		project("Fresh", 9),
	);
	const list = cache.getQueryData(projectListKey(org)) as {
		pages: Project[][];
	};
	expect(list.pages).toEqual([[project("Fresh", 9)]]);
});

test("archiving records the new version and refreshes the list and audit trail", async () => {
	const { client, writes } = respond(() => json(project("Board", 8)));
	const cache = seededCache(project("Board", 7));
	cache.setQueryData(auditEventsKey(org), "existing");
	const reviewed = project("Board", 7);
	await applyProjectChange(client, cache, reviewed, { kind: "archive" });
	expect(writes).toEqual([
		{
			method: "PATCH",
			path: `/v1/organizations/${org}/projects/${id}/status`,
			body: { archived: true, version: 7 },
		},
	]);
	expect(cache.getQueryData(projectDetailKey(org, id))).toEqual(
		project("Board", 8),
	);
	expect(cache.getQueryState(projectListKey(org))?.isInvalidated).toBe(true);
	expect(cache.getQueryState(auditEventsKey(org))?.isInvalidated).toBe(true);
});

test("deleting removes the project detail, list, and indexed results", async () => {
	const { client, writes } = respond(() => new Response(null, { status: 204 }));
	const cache = seededCache(project("Obsolete", 4));
	const reviewed = project("Obsolete", 4);
	await applyProjectChange(client, cache, reviewed, { kind: "delete" });
	expect(writes).toEqual([
		{
			method: "DELETE",
			path: `/v1/organizations/${org}/projects/${id}`,
			body: null,
		},
	]);
	expect(cache.getQueryData(projectDetailKey(org, id))).toBeUndefined();
	expect(cache.getQueryData(projectListKey(org))).toBeUndefined();
	expect(
		cache.getQueryData([...projectSearchPrefix(org), "Build"]),
	).toBeUndefined();
	expect(cache.getQueryData(projectListKey(otherOrg))).toBe("existing");
});

test("a stale archive is not applied and leaves the detail to refetch", async () => {
	const { client } = respond(() => new Response(null, { status: 409 }));
	const cache = seededCache(project("Contended", 3));
	await expect(
		applyProjectChange(client, cache, project("Contended", 3), {
			kind: "unarchive",
		}),
	).rejects.toThrow();
	expect(cache.getQueryData(projectDetailKey(org, id))).toEqual(
		project("Contended", 3),
	);
	expect(cache.getQueryState(projectDetailKey(org, id))?.isInvalidated).toBe(
		true,
	);
});

test("creating an organization invalidates the organization list", async () => {
	const { client, writes } = respond(() => Response.json({ id: otherOrg }));
	const cache = new QueryClient();
	cache.setQueryData(organizationListKey, "existing");
	await applyOrganizationCreation(client, cache, "Acme");
	expect(writes).toEqual([
		{ method: "POST", path: "/v1/organizations", body: { name: "Acme" } },
	]);
	expect(cache.getQueryState(organizationListKey)?.isInvalidated).toBe(true);
});
