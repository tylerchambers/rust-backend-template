import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { createCustomerClient } from "rust-backend-template-sdk";
import {
	projectList,
	setProjectArchived,
} from "../src/infrastructure/projects";

const org = "019d2fa2-99f8-7d09-87ba-12df307e99ed";
const id = "b340a05b-bcaf-4bcb-bfe2-e2300ccf32af";
const origin = "https://projects.test";

test("each archive filter and search term starts its own cursor", async () => {
	const page = Array.from({ length: 50 }, (_, index) => ({
		id: `b340a05b-bcaf-4bcb-bfe2-${String(index).padStart(12, "0")}`,
		organization_id: org,
		name: "Build%_",
		archived: false,
		version: 4,
	}));
	const client = createCustomerClient(origin, () => "");
	const requests: [string | null, string | null, string | null][] = [];
	client.use({
		onRequest: ({ request }) => {
			const params = new URL(request.url).searchParams;
			const q = params.get("q");
			const after = params.get("after");
			const archived = params.get("archived");
			requests.push([q, after, archived]);
			return Response.json(q === "Build%_" && !after && !archived ? page : []);
		},
	});
	const cache = new QueryClient({
		defaultOptions: { queries: { staleTime: Infinity } },
	});
	await cache.fetchInfiniteQuery(projectList(client, org));
	const found = await cache.fetchInfiniteQuery({
		...projectList(client, org, "Build%_"),
		pages: 2,
	});
	await cache.fetchInfiniteQuery(projectList(client, org, "New"));
	await cache.fetchInfiniteQuery(projectList(client, org, "Build%_", true));
	await cache.fetchInfiniteQuery(projectList(client, org, "", true));
	expect(requests).toEqual([
		[null, null, null],
		["Build%_", null, null],
		["Build%_", "b340a05b-bcaf-4bcb-bfe2-000000000049", null],
		["New", null, null],
		["Build%_", null, "true"],
		[null, null, "true"],
	]);
	expect(found.pages.map((rows) => rows.length)).toEqual([50, 0]);
});

test("restoring sends the reviewed version and protected write headers", async () => {
	const header = { Origin: origin, "x-csrf-token": "current" };
	const client = createCustomerClient(origin, () => header["x-csrf-token"]);
	const writes: { method: string; path: string; body: unknown }[] = [];
	const reviewed = {
		organizationId: org,
		id,
		name: "Review",
		archived: true,
		version: 7,
	};
	client.use({
		onRequest: async ({ request }) => {
			expect(request.headers.get("Origin")).toBe(origin);
			expect(request.headers.get("x-csrf-token")).toBe("current");
			expect(request.redirect).toBe("error");
			const url = new URL(request.url);
			writes.push({
				method: request.method,
				path: url.pathname + url.search,
				body: request.body === null ? null : await request.json(),
			});
			return Response.json({
				organization_id: org,
				id,
				name: "Review",
				archived: false,
				version: 8,
			});
		},
	});
	const active = await setProjectArchived(client, reviewed, false, header);
	expect(active).toEqual({ ...reviewed, archived: false, version: 8 });
	const path = `/v1/organizations/${org}/projects/${id}`;
	expect(writes).toEqual([
		{
			method: "PATCH",
			path: `${path}/status`,
			body: { archived: false, version: 7 },
		},
	]);
});
