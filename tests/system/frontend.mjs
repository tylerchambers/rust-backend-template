import assert from "node:assert/strict";
import { createRequire } from "node:module";
import path from "node:path";

const root = path.resolve(import.meta.dir, "../..");
const require = createRequire(path.join(root, "sdk/package.json"));
const { chromium } = require("playwright");

const DIST = path.join(root, "apps/frontend/dist");
const USER_A = {
	user_id: "0199cf64-3983-790b-8f65-1c61039eb751",
	email: "alice@example.test",
};
const USER_B = {
	user_id: "0199cf64-3983-790b-8f65-1c61039eb752",
	email: "bob@example.test",
};
const ORG_A = "0199cf64-3983-790b-8f65-1c61039eb761";
const PROJ_A = "0199cf64-3983-790b-8f65-1c61039eb771";
const INV_BOB = "0199cf64-3983-790b-8f65-1c61039eb781";
const INV_CHARLIE = "0199cf64-3983-790b-8f65-1c61039eb782";
const SESS_1 = "0199cf64-3983-790b-8f65-1c61039eb791";
const SESS_2 = "0199cf64-3983-790b-8f65-1c61039eb792";
const CSRF_TOKEN = "a".repeat(64);

function wireSession(id, isCurrent) {
	return {
		id,
		is_current: isCurrent,
		created_at: "2026-11-29T10:00:00Z",
		last_seen_at: "2026-11-29T14:00:00Z",
		expires_at: "2026-12-06T10:00:00Z",
	};
}

const state = {
	currentUser: USER_A,
	confirmCalls: 0,
	confirmStatus: 200,
	acceptCalls: 0,
	acceptStatus: 204,
	holdMe: null,
	requestLog: [],
	orgs: [{ id: ORG_A, name: "Org Alpha", is_admin: true }],
	members: [
		{ user_id: USER_A.user_id, email: USER_A.email, is_admin: true },
		{ user_id: USER_B.user_id, email: USER_B.email, is_admin: true },
	],
	invitations: [
		{
			id: INV_BOB,
			email: USER_B.email,
			is_admin: false,
			status: "pending",
			expires_at: "2026-12-31T00:00:00Z",
		},
		{
			id: INV_CHARLIE,
			email: "charlie@example.test",
			is_admin: false,
			status: "pending",
			expires_at: "2026-12-31T00:00:00Z",
		},
	],
	project: {
		id: PROJ_A,
		organization_id: ORG_A,
		name: "Alpha Project",
		version: 1,
		archived: false,
	},
	sessionsMode: "pair",
	sessionsPage2Fail: false,
	projectConflictMode: false,
	projectDetail503Once: false,
	forceForbiddenOrg: false,
	notifications: [
		{
			id: "0199cf64-3983-790b-8f65-1c61039eb7a1",
			organization_id: ORG_A,
			organization_name: "Org Alpha",
			kind: "project.created",
			audience: "organization",
			recipient_user_id: null,
			actor_id: USER_A.user_id,
			subject_id: PROJ_A,
			payload: { project_name: "Alpha Project" },
			state: "unread",
			occurred_at: "2026-12-09T10:00:00Z",
		},
		{
			id: "0199cf64-3983-790b-8f65-1c61039eb7a2",
			organization_id: "0199cf64-3983-790b-8f65-1c61039eb762",
			organization_name: "Org Beta",
			kind: "invitation.accepted",
			audience: "user",
			recipient_user_id: USER_A.user_id,
			actor_id: USER_B.user_id,
			subject_id: INV_BOB,
			payload: { invitee_email: USER_B.email, is_admin: false },
			state: "read",
			occurred_at: "2026-12-09T11:00:00Z",
		},
	],
};

function csrfCookieHeader() {
	return `__Host-csrf=${CSRF_TOKEN}; Secure; Path=/; SameSite=Strict`;
}

const server = Bun.serve({
	port: 0,
	hostname: "127.0.0.1",
	async fetch(request) {
		const url = new URL(request.url);
		const pathname = url.pathname;
		state.requestLog.push(`${request.method} ${pathname}${url.search}`);

		if (
			pathname === "/" ||
			pathname === "/sign-in" ||
			pathname === "/accept-invitation" ||
			pathname === "/notifications" ||
			pathname === "/account/settings" ||
			pathname === "/organizations" ||
			pathname.startsWith("/organizations/")
		) {
			return new Response(Bun.file(path.join(DIST, "index.html")), {
				headers: { "content-type": "text/html; charset=utf-8" },
			});
		}
		if (pathname.startsWith("/assets/")) {
			const file = Bun.file(path.join(DIST, pathname));
			if (await file.exists()) return new Response(file);
			return new Response("Not found", { status: 404 });
		}

		if (!["GET", "HEAD", "OPTIONS"].includes(request.method)) {
			const headerCsrf = request.headers.get("x-csrf-token");
			const cookieHeader = request.headers.get("cookie") ?? "";
			const cookieCsrf = cookieHeader
				.split(";")
				.map((s) => s.trim())
				.find((s) => s.startsWith("__Host-csrf="))
				?.slice("__Host-csrf=".length);
			if (headerCsrf?.length !== 64 || headerCsrf !== cookieCsrf) {
				return Response.json({ code: "forbidden" }, { status: 403 });
			}
		}

		if (pathname === "/v1/auth/confirmation" && request.method === "GET") {
			return new Response("<!doctype html><title>Confirm</title>", {
				status: 200,
				headers: {
					"content-type": "text/html; charset=utf-8",
					"set-cookie": csrfCookieHeader(),
				},
			});
		}

		if (pathname === "/v1/auth/request" && request.method === "POST") {
			const body = await request.json();
			if (body.email === "bad@invalid") {
				return Response.json({ code: "invalid_input" }, { status: 400 });
			}
			return new Response(null, { status: 202 });
		}

		if (pathname === "/v1/auth/confirm" && request.method === "POST") {
			state.confirmCalls += 1;
			await Bun.sleep(40);
			if (state.confirmStatus !== 200) {
				return Response.json(
					{
						code:
							state.confirmStatus === 429 ? "rate_limited" : "unauthenticated",
					},
					{ status: state.confirmStatus },
				);
			}
			state.currentUser = USER_B;
			return Response.json({ user_id: USER_B.user_id }, { status: 200 });
		}

		if (pathname === "/v1/auth/logout" && request.method === "POST") {
			state.currentUser = null;
			return new Response(null, { status: 204 });
		}

		if (pathname === "/v1/me" && request.method === "GET") {
			if (state.holdMe) {
				await state.holdMe.promise;
			}
			if (!state.currentUser) {
				return Response.json({ code: "unauthenticated" }, { status: 401 });
			}
			return Response.json(state.currentUser, { status: 200 });
		}

		if (
			pathname === `/v1/organizations/${ORG_A}/invitations/${INV_BOB}/accept` &&
			request.method === "POST"
		) {
			state.acceptCalls += 1;
			await Bun.sleep(30);
			if (!state.currentUser) {
				return Response.json({ code: "unauthenticated" }, { status: 401 });
			}
			if (state.acceptStatus !== 204) {
				return Response.json(
					{ code: "forbidden" },
					{ status: state.acceptStatus },
				);
			}
			return new Response(null, { status: 204 });
		}

		if (!state.currentUser) {
			return Response.json({ code: "unauthenticated" }, { status: 401 });
		}

		if (
			pathname === "/v1/me/notifications/active-count" &&
			request.method === "GET"
		) {
			return Response.json({
				count: state.notifications.filter((row) => row.state !== "dismissed")
					.length,
			});
		}

		if (pathname === "/v1/me/notifications" && request.method === "GET") {
			const filter = url.searchParams.get("filter") ?? "active";
			return Response.json(
				state.notifications
					.filter((row) =>
						filter === "all"
							? true
							: filter === "dismissed"
								? row.state === "dismissed"
								: row.state !== "dismissed",
					)
					.toSorted((a, b) => b.occurred_at.localeCompare(a.occurred_at)),
			);
		}

		const dismissal = /^\/v1\/me\/notifications\/([0-9a-f-]+)\/dismiss$/.exec(
			pathname,
		);
		if (dismissal && request.method === "POST") {
			state.notifications = state.notifications.map((row) =>
				row.id === dismissal[1] ? { ...row, state: "dismissed" } : row,
			);
			return new Response(null, { status: 204 });
		}

		if (pathname === "/v1/me/invitations" && request.method === "GET") {
			return Response.json([]);
		}

		if (pathname === "/v1/auth/sessions" && request.method === "GET") {
			const after = url.searchParams.get("after");
			if (state.sessionsMode === "pair") {
				return Response.json(
					after ? [] : [wireSession(SESS_1, true), wireSession(SESS_2, false)],
				);
			}
			if (!after) {
				return Response.json(
					Array.from({ length: 50 }, (_, i) =>
						wireSession(
							`0199cf64-3983-790b-8f65-${String(100 + i).padStart(12, "0")}`,
							i === 0,
						),
					),
				);
			}
			if (state.sessionsPage2Fail) {
				return Response.json({ code: "unavailable" }, { status: 503 });
			}
			return Response.json([wireSession(SESS_1, false)]);
		}

		if (
			pathname === "/v1/auth/sessions/revoke-all" &&
			request.method === "POST"
		) {
			state.currentUser = null;
			return new Response(null, { status: 204 });
		}

		if (pathname === "/v1/organizations" && request.method === "GET") {
			if (state.currentUser.user_id === USER_B.user_id) {
				return Response.json([]);
			}
			return Response.json(state.orgs);
		}

		if (pathname === "/v1/organizations" && request.method === "POST") {
			const body = await request.json();
			const id = "0199cf64-3983-790b-8f65-1c61039eb762";
			state.orgs.push({ id, name: body.name, is_admin: true });
			return Response.json({ id }, { status: 201 });
		}

		if (pathname === `/v1/organizations/${ORG_A}` && request.method === "GET") {
			if (state.forceForbiddenOrg) {
				return Response.json({ code: "forbidden" }, { status: 403 });
			}
			const org = state.orgs.find((row) => row.id === ORG_A);
			if (!org) {
				return Response.json({ code: "forbidden" }, { status: 403 });
			}
			return Response.json(org);
		}

		if (
			state.forceForbiddenOrg &&
			pathname.startsWith(`/v1/organizations/${ORG_A}/`)
		) {
			return Response.json({ code: "forbidden" }, { status: 403 });
		}

		if (
			pathname === `/v1/organizations/${ORG_A}/member-directory` &&
			request.method === "GET"
		) {
			return Response.json(state.members);
		}

		if (
			pathname === `/v1/organizations/${ORG_A}/invitations` &&
			request.method === "GET"
		) {
			return Response.json(state.invitations);
		}

		if (
			pathname ===
				`/v1/organizations/${ORG_A}/invitations/${INV_CHARLIE}/revoke` &&
			request.method === "POST"
		) {
			await Bun.sleep(60);
			state.invitations = state.invitations.map((inv) =>
				inv.id === INV_CHARLIE ? { ...inv, status: "revoked" } : inv,
			);
			return new Response(null, { status: 204 });
		}

		if (
			pathname ===
				`/v1/organizations/${ORG_A}/members/${USER_B.user_id}/remove` &&
			request.method === "POST"
		) {
			state.members = state.members.filter((m) => m.user_id !== USER_B.user_id);
			state.invitations = state.invitations.map((inv) =>
				inv.email === USER_B.email ? { ...inv, status: "revoked" } : inv,
			);
			return new Response(null, { status: 204 });
		}

		if (
			pathname ===
				`/v1/organizations/${ORG_A}/members/${USER_A.user_id}/remove` &&
			request.method === "POST"
		) {
			state.orgs = [];
			state.members = state.members.filter((m) => m.user_id !== USER_A.user_id);
			return new Response(null, { status: 204 });
		}

		if (
			pathname ===
				`/v1/organizations/${ORG_A}/members/${USER_A.user_id}/role` &&
			request.method === "POST"
		) {
			state.currentUser = null;
			return new Response(null, { status: 204 });
		}

		if (
			pathname ===
				`/v1/organizations/${ORG_A}/members/${USER_B.user_id}/role` &&
			request.method === "POST"
		) {
			const body = await request.json();
			state.members = state.members.map((m) =>
				m.user_id === USER_B.user_id ? { ...m, is_admin: body.is_admin } : m,
			);
			return new Response(null, { status: 204 });
		}

		if (
			pathname === `/v1/organizations/${ORG_A}/audit-events` &&
			request.method === "GET"
		) {
			return Response.json([]);
		}

		if (
			pathname === `/v1/organizations/${ORG_A}/projects` &&
			request.method === "GET"
		) {
			return Response.json([state.project]);
		}

		if (
			pathname === `/v1/organizations/${ORG_A}/projects/${PROJ_A}` &&
			request.method === "GET"
		) {
			if (state.projectDetail503Once) {
				state.projectDetail503Once = false;
				return Response.json({ code: "unavailable" }, { status: 503 });
			}
			return Response.json(state.project);
		}

		if (
			pathname === `/v1/organizations/${ORG_A}/projects/${PROJ_A}` &&
			request.method === "PATCH"
		) {
			const body = await request.json();
			if (state.projectConflictMode) {
				state.projectConflictMode = false;
				state.project = {
					...state.project,
					name: "Server Updated",
					version: 2,
				};
				return Response.json({ code: "conflict" }, { status: 409 });
			}
			state.project = {
				...state.project,
				name: body.name,
				version: state.project.version + 1,
			};
			return Response.json(state.project);
		}

		return Response.json({ code: "not_found" }, { status: 404 });
	},
});

const origin = `http://127.0.0.1:${server.port}`;
const browser = await chromium.launch({ headless: true });

try {
	const context = await browser.newContext({ baseURL: origin });
	const page = await context.newPage();

	// 1. ProjectPage O(1) org breadcrumbs + inline rename Escape/Save focus + 409+503 conflict recovery
	await page.goto(`/organizations/${ORG_A}/projects/${PROJ_A}`);
	const breadcrumbs = page.getByRole("navigation", { name: "Breadcrumb" });
	await breadcrumbs
		.getByRole("link", { name: "Org Alpha", exact: true })
		.waitFor();
	await page
		.getByRole("heading", { name: "Alpha Project", exact: true })
		.waitFor();

	await page.getByRole("button", { name: "Rename project" }).click();
	await page.getByLabel("New project name").waitFor();
	await page.keyboard.press("Escape");
	assert.equal(
		await page.evaluate(() =>
			document.activeElement?.getAttribute("aria-label"),
		),
		"Rename project",
	);

	state.projectConflictMode = true;
	state.projectDetail503Once = true;
	await page.getByRole("button", { name: "Rename project" }).click();
	await page.getByLabel("New project name").fill("My Unsaved Draft");
	await page.getByRole("button", { name: "Save name" }).click();
	await page.getByRole("button", { name: "Retry loading version" }).waitFor();
	assert.equal(
		await page.getByLabel("New project name").inputValue(),
		"My Unsaved Draft",
	);
	await page.getByRole("button", { name: "Retry loading version" }).click();
	await page.getByRole("alert").getByText("Server Updated").waitFor();
	await page
		.getByRole("button", { name: "Continue with this version" })
		.click();
	await page.getByRole("button", { name: "Save name" }).click();
	await page
		.getByRole("heading", { name: "My Unsaved Draft", exact: true })
		.waitFor();
	assert.equal(
		await page.evaluate(() =>
			document.activeElement?.getAttribute("aria-label"),
		),
		"Rename project",
	);

	// 2. ConfirmAction portal hiding/focus, awaited invite revoke, direct role button, member removal refreshing invitations
	await page.goto(`/organizations/${ORG_A}/settings`);
	const revokeCharlie = page.getByRole("button", {
		name: "Revoke invitation for charlie@example.test",
	});
	await revokeCharlie.waitFor();
	await revokeCharlie.focus();
	await page.keyboard.press("Enter");
	await page.getByRole("dialog", { name: "Revoke invitation" }).waitFor();

	state.requestLog.length = 0;
	state.holdMe = Promise.withResolvers();
	await page.evaluate(() => window.dispatchEvent(new Event("focus")));
	await page.getByText("Checking your session…").waitFor();
	assert.equal(
		await page.getByRole("dialog", { name: "Revoke invitation" }).isVisible(),
		false,
	);
	assert.deepEqual(state.requestLog, ["GET /v1/me"]);
	state.holdMe.resolve();
	state.holdMe = null;
	await page.getByRole("dialog", { name: "Revoke invitation" }).waitFor();

	await page.keyboard.press("Escape");
	await page.waitForFunction(
		() =>
			document.activeElement?.getAttribute("aria-label") ===
			"Revoke invitation for charlie@example.test",
	);

	await revokeCharlie.click();
	await page
		.getByRole("dialog", { name: "Revoke invitation" })
		.getByRole("button", { name: "Revoke invitation", exact: true })
		.click();
	await page
		.getByText("Invitation for charlie@example.test revoked.")
		.waitFor();
	assert.equal(
		await page
			.getByRole("table", { name: "Invitations" })
			.getByRole("row")
			.filter({ hasText: "charlie@example.test" })
			.getByText("revoked")
			.count(),
		1,
	);

	await page
		.getByRole("button", { name: `Remove member ${USER_B.email}` })
		.click();
	await page
		.getByRole("dialog", { name: "Remove member" })
		.getByRole("button", { name: "Remove member", exact: true })
		.click();
	await page.getByText(`Removed ${USER_B.email}.`).waitFor();
	await page
		.getByRole("table", { name: "Invitations" })
		.getByRole("row")
		.filter({ hasText: USER_B.email })
		.getByText("revoked")
		.waitFor();

	// 3. Focus preservation across window focus + automatic CSRF bootstrap
	await page.goto("/organizations/new");
	const orgInput = page.getByLabel("Organization name");
	await orgInput.waitFor();
	await orgInput.focus();
	await orgInput.fill("Focus Org");
	await page.evaluate(() => window.dispatchEvent(new Event("focus")));
	await page.waitForFunction(
		() =>
			document.activeElement ===
			document.querySelector('input[type="text"], input:not([type])'),
	);
	assert.equal(await orgInput.inputValue(), "Focus Org");

	await context.clearCookies({ name: "__Host-csrf" });
	state.requestLog.length = 0;
	await page.getByRole("button", { name: "Create organization" }).click();
	await page.waitForURL(`${origin}/`);
	assert.ok(state.requestLog.includes("GET /v1/auth/confirmation"));
	assert.ok(state.requestLog.includes("POST /v1/organizations"));

	// 4. Sessions: Current session badge, tailored revoke copy, no dead Load more, keyboard Escape/focus, page-2 503 recovery
	await page.goto("/account/settings");
	assert.equal(await breadcrumbs.count(), 0);
	const sessionsSection = page.getByRole("region", {
		name: "Sessions",
		exact: true,
	});
	await sessionsSection.getByText("Current session", { exact: true }).waitFor();
	assert.equal(
		await sessionsSection
			.getByRole("button", { name: "Load more sessions" })
			.count(),
		0,
	);
	await sessionsSection
		.getByRole("button", { name: `Revoke session ${SESS_1}` })
		.click();
	await page
		.getByRole("dialog", { name: "Confirm revocation" })
		.getByText(`Revoke your current session (${SESS_1})?`)
		.waitFor();
	await page.keyboard.press("Escape");
	await page.waitForFunction(
		(expected) =>
			document.activeElement?.getAttribute("aria-label") === expected,
		`Revoke session ${SESS_1}`,
	);

	state.sessionsMode = "full";
	state.sessionsPage2Fail = true;
	await page.reload();
	await sessionsSection
		.getByRole("button", { name: "Load more sessions" })
		.click();
	await sessionsSection.getByText("Could not load more sessions").waitFor();
	assert.equal(await sessionsSection.getByRole("listitem").count(), 50);

	// 5. Account-wide notification bell, popover dismissal, center filters, and issue-time ordering
	const bell = page.getByRole("button", { name: "Notifications, 2 active" });
	await bell.waitFor();
	const profile = page.getByRole("button", {
		name: `Profile: ${USER_A.email}`,
	});
	assert.ok(
		await bell.evaluate(
			(element, profileElement) =>
				Boolean(
					element.compareDocumentPosition(profileElement) &
						Node.DOCUMENT_POSITION_FOLLOWING,
				),
			await profile.elementHandle(),
		),
	);
	await bell.click();
	assert.equal(await page.getByText("Recent active notifications").count(), 0);
	const recent = page.getByRole("list", { name: "Recent notifications" });
	await recent.getByText("Org Beta", { exact: true }).waitFor();
	assert.equal(await recent.getByRole("listitem").count(), 2);
	const dismissButton = page.getByRole("button", {
		name: `Dismiss notification: ${USER_B.email} accepted your invitation`,
	});
	await dismissButton.hover();
	await page.getByRole("tooltip", { name: "Dismiss", exact: true }).waitFor();
	const itemBox = await recent.getByRole("listitem").first().boundingBox();
	const dismissBox = await dismissButton.boundingBox();
	assert.ok(
		itemBox && dismissBox && dismissBox.height >= itemBox.height - 1,
		JSON.stringify({ itemBox, dismissBox }),
	);
	assert.ok(
		itemBox &&
			dismissBox &&
			itemBox.x + itemBox.width - (dismissBox.x + dismissBox.width) >= 8,
	);
	assert.equal((await dismissButton.locator("svg").boundingBox())?.height, 20);
	await dismissButton.click();
	await page.getByRole("button", { name: "Notifications, 1 active" }).waitFor();
	assert.equal(await recent.getByRole("listitem").count(), 1);
	await page.getByRole("link", { name: "View all notifications" }).click();
	await page.waitForURL(`${origin}/notifications`);
	assert.equal(await breadcrumbs.count(), 0);
	const center = page.getByRole("region", { name: "Notifications" });
	await center.getByText("New project: Alpha Project").waitFor();
	assert.equal(await center.getByRole("listitem").count(), 1);
	await page.getByRole("tab", { name: "Dismissed", exact: true }).click();
	await center.getByText("Org Beta", { exact: true }).waitFor();
	await center.getByText("Dismissed", { exact: true }).waitFor();
	assert.equal(await center.getByRole("listitem").count(), 1);
	await page.getByRole("tab", { name: "Active + dismissed" }).click();
	await center.getByText("New project: Alpha Project").waitFor();
	assert.equal(await center.getByRole("listitem").count(), 2);
	const orderedNotifications = await center
		.getByRole("listitem")
		.allTextContents();
	assert.match(orderedNotifications[0], /accepted your invitation/);
	assert.match(orderedNotifications[1], /New project: Alpha Project/);
	assert.ok(
		state.requestLog.includes("GET /v1/me/notifications?filter=dismissed"),
	);
	assert.ok(state.requestLog.includes("GET /v1/me/notifications?filter=all"));

	// 6. External 403 hides stale breadcrumbs and transitions removed org to unavailable
	state.forceForbiddenOrg = true;
	state.orgs = [];
	await page.goto(`/organizations/${ORG_A}/projects/${PROJ_A}`);
	await page
		.getByRole("alert")
		.getByText("You don’t have permission")
		.waitFor();
	assert.equal(await breadcrumbs.getByText("Alpha Project").count(), 0);
	assert.equal(await breadcrumbs.getByText("Org Alpha").count(), 0);
	state.forceForbiddenOrg = false;
	state.orgs = [{ id: ORG_A, name: "Org Alpha", is_admin: true }];

	await page.goto(`/organizations/${ORG_A}/settings`);
	await page.getByRole("tab", { name: "Audit events" }).waitFor();
	state.forceForbiddenOrg = true;
	state.orgs = [];
	await page.getByRole("tab", { name: "Audit events" }).click();
	await page
		.getByRole("heading", { name: "Organization not available" })
		.waitFor();
	state.forceForbiddenOrg = false;
	state.orgs = [{ id: ORG_A, name: "Org Alpha", is_admin: true }];

	// 7. Self-removal and self-demotion (via direct role button)
	state.members = [
		{ user_id: USER_A.user_id, email: USER_A.email, is_admin: true },
		{ user_id: USER_B.user_id, email: USER_B.email, is_admin: true },
	];
	await page.goto(`/organizations/${ORG_A}/settings`);
	await page.reload();
	await page
		.getByRole("button", { name: `Remove member ${USER_A.email}` })
		.waitFor();
	state.requestLog.length = 0;
	await page
		.getByRole("button", { name: `Remove member ${USER_A.email}` })
		.click();
	await page
		.getByRole("dialog", { name: "Remove member" })
		.getByRole("button", { name: "Remove member", exact: true })
		.click();
	await page
		.getByRole("heading", { name: "Organization not available" })
		.waitFor();
	assert.equal(
		state.requestLog.some((entry) => entry.includes("/member-directory")),
		false,
	);

	state.orgs = [{ id: ORG_A, name: "Org Alpha", is_admin: true }];
	state.members = [
		{ user_id: USER_A.user_id, email: USER_A.email, is_admin: true },
		{ user_id: USER_B.user_id, email: USER_B.email, is_admin: true },
	];
	await page.reload();
	await page
		.getByRole("button", { name: `Make ${USER_A.email} a member` })
		.click();
	state.requestLog.length = 0;
	await page
		.getByRole("dialog", { name: "Change role" })
		.getByRole("button", { name: "Change role", exact: true })
		.click();
	await page.getByLabel("Email address").waitFor();
	assert.equal(new URL(page.url()).pathname, "/");
	assert.deepEqual(state.requestLog, [
		`POST /v1/organizations/${ORG_A}/members/${USER_A.user_id}/role`,
		"GET /v1/me",
	]);

	// 8. AcceptInvitation frontend route: 401 message, double-submit guard, accepted state disables re-submit and links to org
	const inviteTab = await context.newPage();
	await inviteTab.goto(
		`/accept-invitation#${ORG_A}:${INV_BOB}:${"c".repeat(64)}`,
	);
	await inviteTab.waitForFunction(() => location.hash === "");
	await inviteTab
		.getByRole("button", { name: "Accept invitation", exact: true })
		.click();
	await inviteTab
		.getByRole("alert")
		.getByText(/Sign in with the invited email address/i)
		.waitFor();

	state.currentUser = USER_A;
	state.acceptCalls = 0;
	state.acceptStatus = 204;
	await inviteTab.evaluate(() => {
		const btn = document.querySelector("button:not(.skip-link)");
		btn.click();
		btn.click();
	});
	await inviteTab.getByText("Invitation accepted.", { exact: true }).waitFor();
	assert.equal(state.acceptCalls, 1);
	assert.equal(
		await inviteTab
			.getByRole("button", { name: "Accept invitation", exact: true })
			.count(),
		0,
	);
	assert.equal(
		await inviteTab.evaluate(() => document.activeElement?.textContent?.trim()),
		"Open organization",
	);
	await inviteTab.close();

	// 9. Cross-tab BroadcastChannel sign-in switch, logout URL reset, SignIn keyboard/error recovery, ConfirmSignIn 429 & double-click guard
	state.currentUser = USER_A;
	state.orgs = [{ id: ORG_A, name: "Org Alpha", is_admin: true }];
	await page.goto(`/organizations/${ORG_A}/projects/${PROJ_A}`);
	await page.reload();
	await page.getByRole("heading", { name: "My Unsaved Draft" }).waitFor();

	const tab2 = await context.newPage();
	state.confirmCalls = 0;
	state.confirmStatus = 429;
	await tab2.goto(`/sign-in#${"b".repeat(64)}`);
	await tab2.getByRole("button", { name: "Confirm sign in" }).click();
	await tab2
		.getByRole("alert")
		.getByText(/Too many requests/i)
		.waitFor();

	state.confirmCalls = 0;
	state.confirmStatus = 200;
	await tab2.evaluate(() => {
		const btn = document.querySelector("button:not(.skip-link)");
		btn.click();
		btn.click();
	});
	await tab2.getByText(USER_B.email, { exact: true }).waitFor();
	assert.equal(state.confirmCalls, 1);

	await page.getByText(USER_B.email, { exact: true }).waitFor();

	await page.getByRole("button", { name: `Profile: ${USER_B.email}` }).click();
	await page.getByRole("menuitem", { name: "Log out" }).click();
	await page.getByLabel("Email address").waitFor();
	assert.equal(new URL(page.url()).pathname, "/");
	await tab2.getByLabel("Email address").waitFor();

	await page.getByLabel("Email address").fill("bad@invalid");
	await page.getByRole("button", { name: "Send sign-in link" }).click();
	await page.getByRole("alert").getByText("Check the email address").waitFor();
	await page.getByLabel("Email address").fill("alice@example.test");
	assert.equal(await page.getByRole("alert").count(), 0);
	await page.getByRole("button", { name: "Send sign-in link" }).click();
	await page.getByRole("heading", { name: "Check your inbox" }).waitFor();
	assert.equal(
		await page.evaluate(() => document.activeElement?.textContent?.trim()),
		"Use a different email",
	);
	await page.keyboard.press("Enter");
	await page.waitForFunction(
		() => document.activeElement?.getAttribute("name") === "email",
	);

	console.log(
		"PASS: frontend regressions (O(1) org detail, session metadata, accept-invitation, direct role button, cross-tab sync, CSRF, focus)",
	);
} finally {
	await browser.close();
	server.stop(true);
}
