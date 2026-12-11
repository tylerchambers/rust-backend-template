import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { createAdminClient } from "rust-backend-template-sdk";
import { buildAuditFilter } from "../src/AuditFilter";
import { AdminApi } from "../src/api";
import { project } from "../src/models";
import { resourcePages } from "../src/resourcePages";
import {
	accountMembershipsSpec,
	invitationSpec,
	projectSpec,
} from "../src/resources";

const origin = "https://installation.example.test";
const org = "019d2fa2-99f8-7d09-87ba-12df307e99ed";
const id = "b340a05b-bcaf-4bcb-bfe2-e2300ccf32af";

test("account memberships page by organization ID rather than repeatedly fetching the same account", async () => {
	const all = Array.from({ length: 51 }, (_, n) => ({
		account_id: id,
		organization_id: `019d2fa2-99f8-7d09-87ba-${String(n).padStart(12, "0")}`,
		organization_name: `Tenant ${n}`,
		disabled: false,
		is_admin: false,
		email: "account@example.test",
	}));
	const client = createAdminClient({
		baseUrl: origin,
		csrfToken: () => "",
		fetch: async (request) => {
			const url = new URL(request.url);
			expect(url.pathname).toBe(`/v1/admin/accounts/${id}/memberships`);
			const after = url.searchParams.get("after");
			const start = after
				? all.findIndex((row) => row.organization_id === after) + 1
				: 0;
			return Response.json(all.slice(start, start + 50));
		},
	});
	const cache = new QueryClient({
		defaultOptions: { queries: { retry: false } },
	});
	const pages = await cache.fetchInfiniteQuery({
		...resourcePages(
			new AdminApi(client),
			{ resource: "memberships", id },
			accountMembershipsSpec,
			"",
			{},
		),
		pages: 2,
	});
	expect(pages.pages.flat()).toEqual(all);
});

test("organization-scoped project searches do not reuse global or differently filtered pages", async () => {
	const row = {
		id,
		name: "Customer export",
		organization_id: org,
		organization_name: "Analytics",
		organization_archived: false,
		archived: false,
		version: 1,
	};
	const client = createAdminClient({
		baseUrl: origin,
		csrfToken: () => "",
		fetch: async (request) => {
			const query = new URL(request.url).searchParams;
			return Response.json(
				query.get("organization") === org && query.get("q") === "export"
					? [row]
					: [],
			);
		},
	});
	const cache = new QueryClient({
		defaultOptions: { queries: { staleTime: Infinity, retry: false } },
	});
	const api = new AdminApi(client);
	const local = { resource: "projects", organization: org } as const;
	const search = (scope: typeof local | { resource: "projects" }, q: string) =>
		cache.fetchInfiniteQuery(resourcePages(api, scope, projectSpec, q, {}));
	expect((await search(local, "export")).pages.flat()).toEqual([row]);
	expect(
		(await search({ resource: "projects" }, "export")).pages.flat(),
	).toEqual([]);
	expect((await search(local, "other")).pages.flat()).toEqual([]);
});

test("an organization detail rejects another tenant’s project instead of offering a misleading action", async () => {
	const row = {
		id,
		name: "Wrong tenant",
		organization_id: id,
		organization_name: "Other",
		organization_archived: false,
		archived: false,
		version: 1,
	};
	const client = createAdminClient({
		baseUrl: origin,
		csrfToken: () => "",
		fetch: async () => Response.json([row]),
	});
	const api = new AdminApi(client);
	await expect(
		api.list(
			{ resource: "projects", organization: org },
			{},
			project,
			new AbortController().signal,
		),
	).rejects.toThrow("outside the requested collection");
});

test("a malformed lifecycle version or mismatched detail cannot become an actionable project", async () => {
	for (const patch of [{ version: "7" }, { id: org }]) {
		const client = createAdminClient({
			baseUrl: origin,
			csrfToken: () => "",
			fetch: async () =>
				Response.json({
					id,
					name: "Build",
					organization_id: org,
					organization_name: "Acme",
					organization_archived: false,
					archived: false,
					version: 7,
					...patch,
				}),
		});
		await expect(
			new AdminApi(client).detail(
				"projects",
				id,
				project,
				new AbortController().signal,
			),
		).rejects.toThrow();
	}
});

test("archived organizations must be restored before changing their projects or pending invitations", () => {
	const owner = {
		organization_id: org,
		organization_name: "Analytics",
		organization_archived: true,
	};
	for (const archived of [false, true]) {
		const row = { ...owner, id, name: "Export", version: 3, archived };
		expect(projectSpec.change(row)).toBe(
			"Restore the organization before changing this project.",
		);
		expect(
			projectSpec.change({ ...row, organization_archived: false }),
		).toEqual({
			resource: "projects",
			id,
			action: archived ? "restore" : "archive",
			version: 3,
		});
	}
	const pending = {
		...owner,
		id,
		email: "recipient@example.test",
		is_admin: false,
		status: "pending" as const,
		expires_at: "2026-12-10T00:00:00Z",
	};
	expect(invitationSpec.change(pending)).toBe(
		"Restore the organization before revoking this invitation.",
	);
	expect(
		invitationSpec.change({ ...pending, organization_archived: false }),
	).toEqual({
		resource: "invitations",
		id,
		action: "revoke",
	});
	for (const organization_archived of [true, false]) {
		expect(
			invitationSpec.change({
				...pending,
				organization_archived,
				status: "expired",
			}),
		).toBeNull();
	}
});

test("audit filters reject reversed ranges and malformed actors, then send normalized boundary instants", () => {
	const data = new FormData();
	data.set("from", "2026-05-20T08:00:00+03:00");
	data.set("until", "2026-05-20T04:00:00Z");
	expect(buildAuditFilter(data)).toEqual({
		error: "Until must be later than From.",
	});
	data.set("until", "2026-05-21T04:00:00Z");
	data.set("actor", "not-an-operator-id");
	expect(buildAuditFilter(data)).toEqual({
		error: "Enter a valid operator UUID for Actor ID.",
	});
	data.set("actor", id);
	data.set("resource_type", " project ");
	data.set("action", "archive");
	expect(buildAuditFilter(data)).toEqual({
		filters: {
			actor: id,
			resource_type: "project",
			action: "archive",
			from: "2026-05-20T05:00:00.000Z",
			until: "2026-05-21T04:00:00.000Z",
		},
	});
});
