import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { createBackendClient } from "rust-backend-template-sdk";
import {
	deleteProject,
	projectList,
	setProjectArchived,
} from "../src/infrastructure/projects";

const org = "019d2fa2-99f8-7d09-87ba-12df307e99ed";
const id = "b340a05b-bcaf-4bcb-bfe2-e2300ccf32af";
const origin = "https://projects.test";

test("each indexed prefix has its own cursor and does not replace the live list", async () => {
	const page = Array.from({ length: 50 }, (_, index) => ({
		id: `b340a05b-bcaf-4bcb-bfe2-${String(index).padStart(12, "0")}`,
		organization_id: org,
		name: "Build%_",
		archived: false,
		version: 4,
	}));
	const client = createBackendClient(origin, () => "");
	const requests: [string | null, string | null][] = [];
	client.use({
		onRequest: ({ request }) => {
			const params = new URL(request.url).searchParams;
			const q = params.get("q");
			const after = params.get("after");
			requests.push([q, after]);
			return Response.json(q === "Build%_" && !after ? page : []);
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
	expect(requests).toEqual([
		[null, null],
		["Build%_", null],
		["Build%_", "b340a05b-bcaf-4bcb-bfe2-000000000049"],
		["New", null],
	]);
	expect(found.pages.map((rows) => rows.length)).toEqual([50, 0]);
});

test("status and deletion send the reviewed version and protected write headers", async () => {
	const header = { Origin: origin, "x-csrf-token": "current" };
	const client = createBackendClient(origin, () => header["x-csrf-token"]);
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
			return request.method === "PATCH"
				? Response.json({
						organization_id: org,
						id,
						name: "Review",
						archived: false,
						version: 8,
					})
				: new Response(null, { status: 204 });
		},
	});
	const active = await setProjectArchived(client, reviewed, false, header);
	expect(active).toEqual({ ...reviewed, archived: false, version: 8 });
	await deleteProject(client, active, header);
	const path = `/v1/organizations/${org}/projects/${id}`;
	expect(writes).toEqual([
		{
			method: "PATCH",
			path: `${path}/status`,
			body: { archived: false, version: 7 },
		},
		{ method: "DELETE", path: `${path}?version=8`, body: null },
	]);
});
