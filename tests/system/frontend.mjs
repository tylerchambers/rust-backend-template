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
const INV_ALICE = "0199cf64-3983-790b-8f65-1c61039eb783";
const SESS_1 = "0199cf64-3983-790b-8f65-1c61039eb791";
const SESS_2 = "0199cf64-3983-790b-8f65-1c61039eb792";
const CSRF_TOKEN = "a".repeat(64);

function wireSession(id, isCurrent) {
	return {
		id,
		is_current: isCurrent,
		device_label: isCurrent ? "Safari on iPad" : "Firefox on Windows",
		country_code: isCurrent ? "CA" : null,
		created_at: "2026-11-29T10:00:00Z",
		last_seen_at: "2026-11-29T14:00:00Z",
		expires_at: "2026-12-06T10:00:00Z",
	};
}

const state = {
	currentUser: USER_A,
	confirmCalls: 0,
	confirmStatus: 200,
	pendingEmailChange: null,
	emailChangeStatus: 204,
	acceptCalls: 0,
	receivedInvitations: [
		{
			id: INV_ALICE,
			organization_id: "0199cf64-3983-790b-8f65-1c61039eb763",
			organization_name: "Design team",
			inviter_name: USER_B.email,
			is_admin: false,
			expires_at: "2026-12-31T00:00:00Z",
		},
	],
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
		{
			id: "0199cf64-3983-790b-8f65-1c61039eb7a3",
			organization_id: "0199cf64-3983-790b-8f65-1c61039eb763",
			organization_name: "Design team",
			kind: "invitation.received",
			audience: "mailbox",
			recipient_user_id: null,
			actor_id: USER_B.user_id,
			subject_id: INV_ALICE,
			payload: { inviter_name: USER_B.email },
			state: "unread",
			occurred_at: "2026-12-09T12:00:00Z",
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
			pathname === "/notifications" ||
			pathname === "/invites" ||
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

		if (pathname === "/v1/auth/csrf" && request.method === "GET") {
			return new Response(null, {
				status: 204,
				headers: { "set-cookie": csrfCookieHeader() },
			});
		}

		if (pathname === "/v1/captcha" && request.method === "GET") {
			return Response.json({ provider: "simulated" });
		}

		if (pathname === "/v1/auth/request" && request.method === "POST") {
			if (
				!/^sim1\.sign_in\.\d+\.[0-9a-f]{32}$/.test(
					request.headers.get("x-captcha-token") ?? "",
				)
			) {
				return Response.json({ code: "captcha_failed" }, { status: 400 });
			}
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

		const decision =
			/^\/v1\/me\/notifications\/([0-9a-f-]+)\/(read|dismiss)$/.exec(pathname);
		if (decision && request.method === "POST") {
			state.notifications = state.notifications.map((row) =>
				row.id === decision[1]
					? { ...row, state: decision[2] === "read" ? "read" : "dismissed" }
					: row,
			);
			return new Response(null, { status: 204 });
		}

		if (pathname === "/v1/me/invitations" && request.method === "GET") {
			return Response.json(
				state.currentUser === USER_A ? state.receivedInvitations : [],
			);
		}

		if (
			pathname === `/v1/me/invitations/${INV_ALICE}/accept` &&
			request.method === "POST"
		) {
			state.acceptCalls++;
			const offer = state.receivedInvitations[0];
			if (state.currentUser !== USER_A || !offer) {
				return Response.json({ code: "not_found" }, { status: 404 });
			}
			state.receivedInvitations = [];
			state.notifications = state.notifications.map((row) =>
				row.subject_id === offer.id
					? {
							...row,
							audience: "user",
							recipient_user_id: USER_A.user_id,
							state: "dismissed",
							payload: { ...row.payload, outcome: "accepted" },
						}
					: row,
			);
			state.orgs.push({
				id: offer.organization_id,
				name: offer.organization_name,
				is_admin: offer.is_admin,
			});
			return new Response(null, { status: 204 });
		}

		if (pathname === "/v1/me/email" && request.method === "GET") {
			return Response.json({ pending: state.pendingEmailChange });
		}
		if (pathname === "/v1/me/email/confirm" && request.method === "POST") {
			if (state.emailChangeStatus === 429) {
				return Response.json({ code: "rate_limited" }, { status: 429 });
			}
			state.currentUser = {
				...state.currentUser,
				email: state.pendingEmailChange.email,
			};
			state.pendingEmailChange = null;
			return new Response(null, { status: 204 });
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
			if (
				state.currentUser === USER_B ||
				url.searchParams.get("archived") === "true"
			) {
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
			return Response.json({
				...org,
				can_leave:
					!org.is_admin ||
					state.members.some(
						(member) =>
							member.is_admin && member.user_id !== state.currentUser.user_id,
					),
			});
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
			pathname === `/v1/organizations/${ORG_A}/leave` &&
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
			pathname === `/v1/organizations/${ORG_A}/projects` &&
			request.method === "GET"
		) {
			const term = url.searchParams.get("q")?.toLowerCase() ?? "";
			return Response.json(
				state.project.archived ===
					(url.searchParams.get("archived") === "true") &&
					state.project.name.toLowerCase().includes(term)
					? [state.project]
					: [],
			);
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
			if (body.version !== state.project.version) {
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

async function assertTableFits(row, width) {
	const overflow = await row.getByRole("cell").evaluateAll((cells) => {
		const boxes = new Set();
		for (const cell of cells) {
			for (let box = cell; box && !boxes.has(box); box = box.parentElement) {
				boxes.add(box);
			}
		}
		for (const box of boxes) {
			const bounds = box.getBoundingClientRect();
			if (
				box.scrollWidth > box.clientWidth + 1 ||
				bounds.left < -1 ||
				bounds.right > document.documentElement.clientWidth + 1
			) {
				return `${box.tagName} spans ${bounds.left}…${bounds.right}, content ${box.scrollWidth}, available ${box.clientWidth}`;
			}
		}
		return null;
	});
	assert.equal(overflow, null, `${row} at ${width}px: ${overflow}`);
}

const origin = `http://127.0.0.1:${server.port}`;
const browser = await chromium.launch({ headless: true });

try {
	const context = await browser.newContext({ baseURL: origin });
	const page = await context.newPage();

	await page.goto(`/organizations/${ORG_A}`);
	const projectFilter = page.getByRole("searchbox", {
		name: "Search projects",
	});
	const projectLink = page.getByRole("link", {
		name: "Alpha Project",
		exact: true,
	});
	await projectLink.waitFor();
	const projectTable = page.getByRole("table", { name: "Projects" });
	assert.doesNotMatch(await projectTable.textContent(), /\bversion\b/i);
	const settingsCog = page.getByRole("link", { name: "Organization settings" });
	await settingsCog.focus();
	await page.getByRole("tooltip", { name: "Organization settings" }).waitFor();
	await page.keyboard.press("Escape");
	const newProject = page
		.getByRole("region", { name: "Organization projects" })
		.getByRole("link", { name: "New project" });
	await newProject.focus();
	await page.keyboard.press("Tab");
	assert.ok(
		await projectFilter.evaluate((input) => input === document.activeElement),
	);
	await projectFilter.pressSequentially("notfound");
	await page.getByText("No matching projects.", { exact: true }).waitFor();
	assert.deepEqual(
		state.requestLog.filter((entry) => entry.includes("/projects?q=")),
		[`GET /v1/organizations/${ORG_A}/projects?q=notfound`],
	);
	await projectFilter.press("Escape");
	await projectLink.waitFor();
	assert.equal(await projectFilter.inputValue(), "");
	await projectFilter.fill("Alpha");
	await page.getByText(/Results for “Alpha”/).waitFor();
	await page.getByRole("button", { name: "Clear filter" }).click();
	await projectLink.waitFor();
	assert.ok(
		await projectFilter.evaluate((input) => input === document.activeElement),
	);

	// The detail links to settings; a direct settings visit needs only the two resources.
	const projectPath = `/organizations/${ORG_A}/projects/${PROJ_A}`;
	const projectSettingsPath = `${projectPath}/settings`;
	await page.goto(projectPath);
	const breadcrumbs = page.getByRole("navigation", { name: "Breadcrumb" });
	await breadcrumbs
		.getByRole("link", { name: "Org Alpha", exact: true })
		.waitFor();
	await page
		.getByRole("heading", { name: "Alpha Project", exact: true })
		.waitFor();

	const main = page.getByRole("main");
	assert.doesNotMatch(await main.textContent(), /\bversion\b/i);
	assert.equal(
		await main
			.getByRole("button", { name: /rename|archive|restore|save changes/i })
			.count(),
		0,
	);
	assert.equal(await main.getByRole("textbox").count(), 0);
	const projectSettings = main.getByRole("link", {
		name: "Project settings",
		exact: true,
	});
	await projectSettings.focus();
	await page.getByRole("tooltip", { name: "Project settings" }).waitFor();
	await projectSettings.press("Enter");
	await page.waitForURL(`${origin}${projectSettingsPath}`);
	state.requestLog.length = 0;
	await page.reload();
	await main
		.getByRole("heading", { name: "Alpha Project settings", level: 1 })
		.waitFor();
	await breadcrumbs.getByRole("link", { name: "Org Alpha" }).waitFor();
	assert.deepEqual(await breadcrumbs.getByRole("listitem").allTextContents(), [
		"Organizations",
		"Org Alpha",
		"Alpha Project",
		"Settings",
	]);
	assert.equal(
		await breadcrumbs.locator('[aria-current="page"]').textContent(),
		"Settings",
	);
	assert.deepEqual(
		new Set(
			state.requestLog.filter((entry) => entry.includes("/v1/organizations")),
		),
		new Set([`GET /v1/organizations/${ORG_A}`, `GET /v1${projectPath}`]),
	);
	const general = main.getByRole("region", { name: "General", exact: true });
	const projectName = general.getByLabel("Project name");
	const saveProject = general.getByRole("button", { name: "Save changes" });
	await main
		.getByRole("region", { name: "Project lifecycle" })
		.getByRole("button", { name: "Archive project" })
		.waitFor();
	assert.deepEqual(
		await main.getByRole("heading", { level: 2 }).allTextContents(),
		["General", "Project lifecycle"],
	);
	assert.doesNotMatch(await main.textContent(), /\bversion\b/i);
	assert.equal(await projectName.inputValue(), "Alpha Project");
	assert.ok(await saveProject.isDisabled());
	await projectName.fill("   ");
	assert.ok(await saveProject.isDisabled());

	// A refetch must not replace a dirty field. Escape discards it for the latest name.
	await projectName.fill("Discard this draft");
	state.project = {
		...state.project,
		name: "Refreshed project",
		version: state.project.version + 1,
	};
	state.requestLog.length = 0;
	state.holdMe = Promise.withResolvers();
	await page.evaluate(() => window.dispatchEvent(new Event("focus")));
	await page.getByText("Checking your session…").waitFor();
	assert.equal(await projectName.isVisible(), false);
	assert.deepEqual(state.requestLog, ["GET /v1/me"]);
	state.holdMe.resolve();
	state.holdMe = null;
	await main
		.getByRole("heading", { name: "Refreshed project settings", level: 1 })
		.waitFor();
	assert.equal(await projectName.inputValue(), "Discard this draft");
	await general.getByRole("button", { name: "Cancel" }).press("Escape");
	await projectName.and(page.locator(":focus")).waitFor();
	assert.equal(await projectName.inputValue(), "Refreshed project");
	assert.ok(await saveProject.isDisabled());

	state.project = {
		...state.project,
		name: "Server Updated",
		version: state.project.version + 1,
	};
	state.projectDetail503Once = true;
	await projectName.fill("My Unsaved Draft");
	await saveProject.click();
	const retryProject = general.getByRole("button", {
		name: "Retry loading project",
	});
	await retryProject.waitFor();
	assert.equal(await projectName.inputValue(), "My Unsaved Draft");
	assert.ok(await saveProject.isDisabled());
	await retryProject.click();
	const conflict = general.getByRole("alert");
	await conflict.getByText("Current name: Server Updated").waitFor();
	assert.doesNotMatch(await conflict.textContent(), /\bversion\b/i);
	assert.ok(await saveProject.isDisabled());
	await conflict.getByRole("button", { name: "Keep my draft" }).click();
	await conflict.waitFor({ state: "detached" });
	assert.equal(await projectName.inputValue(), "My Unsaved Draft");
	assert.equal(state.project.name, "Server Updated");
	await saveProject.click();
	await main
		.getByRole("heading", { name: "My Unsaved Draft settings", level: 1 })
		.waitFor();
	await projectName.and(page.locator(":focus")).waitFor();
	assert.equal(await projectName.inputValue(), "My Unsaved Draft");
	assert.equal(new URL(page.url()).pathname, projectSettingsPath);
	assert.equal(
		state.requestLog.filter((entry) => entry === `PATCH /v1${projectPath}`)
			.length,
		2,
	);
	await breadcrumbs.getByRole("link", { name: "My Unsaved Draft" }).click();
	await page.waitForURL(`${origin}${projectPath}`);
	await main
		.getByRole("heading", { name: "My Unsaved Draft", level: 1 })
		.waitFor();

	// 2. ConfirmAction portal hiding/focus, awaited invite revoke, direct role button, member removal refreshing invitations
	await page.goto(`/organizations/${ORG_A}/settings`);
	const revokeCharlie = page.getByRole("button", {
		name: "Revoke invitation for charlie@example.test",
	});
	await revokeCharlie.waitFor();
	const desktop = page.viewportSize();
	const historyTable = page.getByRole("table", {
		name: "Invitations",
		exact: true,
	});
	for (const name of ["Recipient", "Role", "Status", "Expires", "Actions"]) {
		await historyTable
			.getByRole("columnheader", { name, exact: true })
			.waitFor();
	}
	const charlie = historyTable.getByRole("row").filter({ has: revokeCharlie });
	const bob = page
		.getByRole("table", { name: "Members", exact: true })
		.getByRole("row")
		.filter({ hasText: USER_B.email });
	for (const width of [375, 320]) {
		await page.setViewportSize({ width, height: 740 });
		for (const name of [
			/charlie@example\.test/,
			/member/i,
			/pending/i,
			/2026/,
		]) {
			await charlie
				.getByRole("cell", { name })
				.filter({ hasNot: revokeCharlie })
				.waitFor();
		}
		await assertTableFits(charlie, width);
		await bob
			.getByRole("button", { name: `Remove member ${USER_B.email}` })
			.waitFor();
		await assertTableFits(bob, width);
	}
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
	await page
		.getByText(`${USER_B.email} removed from this organization.`)
		.waitFor();
	await page
		.getByRole("table", { name: "Invitations" })
		.getByRole("row")
		.filter({ hasText: USER_B.email })
		.getByText("revoked")
		.waitFor();

	await page.setViewportSize(desktop);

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
	assert.ok(state.requestLog.includes("GET /v1/auth/csrf"));
	assert.ok(state.requestLog.includes("POST /v1/organizations"));

	// 4. Sessions: Current session badge, tailored revoke copy, no dead Load more, keyboard Escape/focus, page-2 503 recovery
	await page.goto("/account/settings");
	assert.equal(await breadcrumbs.count(), 0);
	const sessionsSection = page.getByRole("region", {
		name: "Sessions",
		exact: true,
	});
	await sessionsSection.getByText("Current session", { exact: true }).waitFor();
	const darkMode = page.getByRole("checkbox", { name: "Dark mode" });
	await darkMode.focus();
	await page.keyboard.press("Space");
	assert.ok(await darkMode.isChecked());
	await page.reload();
	await darkMode.waitFor();
	assert.ok(await darkMode.isChecked());
	assert.equal(
		await page.evaluate(
			() => getComputedStyle(document.documentElement).colorScheme,
		),
		"dark",
	);
	await darkMode.uncheck();
	await sessionsSection.getByText("Safari on iPad", { exact: true }).waitFor();
	await sessionsSection.getByText(/Signed in from Canada/).waitFor();
	await sessionsSection.getByText("Location unavailable").waitFor();
	assert.equal(await sessionsSection.getByText(SESS_1).count(), 0);
	assert.equal(
		await sessionsSection
			.getByRole("button", { name: "Rotate current session" })
			.count(),
		0,
	);
	assert.equal(
		await sessionsSection
			.getByRole("button", { name: "Load more sessions" })
			.count(),
		0,
	);
	await sessionsSection
		.getByRole("button", { name: "Revoke current session" })
		.click();
	await page
		.getByRole("dialog", { name: "Confirm revocation" })
		.getByText("This browser will be signed out.")
		.waitFor();
	await page.keyboard.press("Escape");
	await page.waitForFunction(
		(expected) =>
			document.activeElement?.getAttribute("aria-label") === expected,
		"Revoke current session",
	);

	state.sessionsMode = "full";
	state.sessionsPage2Fail = true;
	await page.reload();
	await sessionsSection
		.getByRole("button", { name: "Load more sessions" })
		.click();
	await sessionsSection.getByText("Could not load more sessions").waitFor();
	const sessionRows = sessionsSection
		.getByRole("table", { name: "Active sessions" })
		.getByRole("row")
		.filter({ has: page.getByRole("cell") });
	assert.equal(await sessionRows.count(), 50);

	// The bell counts invitations as well as activity; dismissing activity leaves the invitation.
	const bell = page.getByRole("button", { name: "Notifications, 3 active" });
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
	const invitationTitle = `${USER_B.email} invited you to Design team`;
	const invitationLink = page.getByRole("link", { name: invitationTitle });
	await invitationLink.waitFor();
	assert.equal(
		await page
			.getByRole("dialog")
			.getByRole("button", { name: "Accept invitation from Design team" })
			.count(),
		0,
	);
	assert.equal(await page.getByText("Recent active notifications").count(), 0);
	const recent = page.getByRole("list", { name: "Recent notifications" });
	await recent.getByText("Org Beta", { exact: true }).waitFor();
	assert.equal(await recent.getByRole("listitem").count(), 3);
	const dismissButton = page.getByRole("button", {
		name: `Dismiss notification: ${USER_B.email} accepted your invitation`,
	});
	await dismissButton.hover();
	await page.getByRole("tooltip", { name: "Dismiss", exact: true }).waitFor();
	const itemBox = await recent
		.getByRole("listitem")
		.filter({ has: dismissButton })
		.boundingBox();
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
	await page.getByRole("button", { name: "Notifications, 2 active" }).waitFor();
	assert.equal(await recent.getByRole("listitem").count(), 2);
	await page.getByRole("link", { name: "View all notifications" }).click();
	await page.waitForURL(`${origin}/notifications`);
	assert.equal(await breadcrumbs.count(), 0);
	const center = page.getByRole("region", { name: "Notifications" });
	await center.getByText("New project: Alpha Project").waitFor();
	const notificationTable = center.getByRole("table", {
		name: "Notifications",
	});
	const entries = notificationTable
		.getByRole("row")
		.filter({ has: page.getByRole("cell") });
	assert.equal(await entries.count(), 2);
	await center.getByRole("link", { name: invitationTitle }).waitFor();
	await page.getByRole("tab", { name: "Dismissed", exact: true }).click();
	await notificationTable
		.getByRole("cell", { name: "Org Beta", exact: true })
		.waitFor();
	await notificationTable
		.getByRole("cell", { name: "Dismissed", exact: true })
		.waitFor();
	assert.equal(await entries.count(), 1);
	assert.equal(
		await center.getByRole("link", { name: invitationTitle }).count(),
		0,
	);
	await page.getByRole("tab", { name: "All", exact: true }).click();
	await center.getByText("New project: Alpha Project").waitFor();
	assert.equal(await entries.count(), 3);
	const orderedNotifications = await entries.allTextContents();
	assert.ok(orderedNotifications[0].includes(invitationTitle));
	assert.match(orderedNotifications[1], /accepted your invitation/);
	assert.match(orderedNotifications[2], /New project: Alpha Project/);
	assert.ok(
		state.requestLog.includes("GET /v1/me/notifications?filter=dismissed"),
	);
	assert.ok(state.requestLog.includes("GET /v1/me/notifications?filter=all"));
	const projectNotice = entries.filter({
		hasText: "New project: Alpha Project",
	});
	await projectNotice
		.getByRole("button", { name: /Dismiss notification/ })
		.press("Enter");
	await projectNotice
		.getByRole("cell", { name: "Dismissed", exact: true })
		.waitFor();
	await page
		.getByRole("tab", { name: "All", exact: true })
		.and(page.locator(":focus"))
		.waitFor();
	await center.getByRole("link", { name: invitationTitle }).click();
	await page.waitForURL(`${origin}/invites`);
	await page
		.getByRole("button", { name: "Accept invitation from Design team" })
		.waitFor();

	// 6. External 403 hides stale breadcrumbs and transitions removed org to unavailable
	state.forceForbiddenOrg = true;
	state.orgs = [];
	for (const path of [projectPath, projectSettingsPath]) {
		await page.goto(path);
		await page
			.getByRole("alert")
			.getByText("This request was not allowed")
			.waitFor();
		assert.equal(await breadcrumbs.getByText("My Unsaved Draft").count(), 0);
		assert.equal(await breadcrumbs.getByText("Org Alpha").count(), 0);
		assert.equal(await projectName.count(), 0);
	}
	state.forceForbiddenOrg = false;
	state.orgs = [{ id: ORG_A, name: "Org Alpha", is_admin: true }];

	await page.goto(`/organizations/${ORG_A}/settings`);
	await page.getByRole("table", { name: "Members", exact: true }).waitFor();
	state.forceForbiddenOrg = true;
	state.orgs = [];
	await page.evaluate(() => window.dispatchEvent(new Event("focus")));
	await page
		.getByRole("heading", { name: "Organization not available" })
		.waitFor();
	state.forceForbiddenOrg = false;
	state.orgs = [{ id: ORG_A, name: "Org Alpha", is_admin: true }];

	// 7. Leave through membership settings, not through self-removal. Self-demotion signs out.
	state.members = [
		{ user_id: USER_A.user_id, email: USER_A.email, is_admin: true },
		{ user_id: USER_B.user_id, email: USER_B.email, is_admin: true },
	];
	await page.goto(`/organizations/${ORG_A}/settings`);
	const selfRow = page
		.getByRole("table", { name: "Members", exact: true })
		.getByRole("row")
		.filter({ hasText: USER_A.email });
	await selfRow
		.getByRole("button", { name: `Make ${USER_A.email} a member` })
		.waitFor();
	assert.equal(
		await selfRow.getByRole("button", { name: /Remove member/ }).count(),
		0,
	);
	state.requestLog.length = 0;
	await page.getByRole("button", { name: "Leave organization" }).click();
	await page
		.getByRole("dialog", { name: "Leave organization" })
		.getByRole("button", { name: "Leave organization", exact: true })
		.click();
	await page.waitForURL(`${origin}/`);
	await page
		.getByRole("table", { name: "Active organizations" })
		.getByText("No organizations yet.")
		.waitFor();
	assert.equal(
		await page.getByRole("button", { name: "View archived" }).count(),
		0,
	);
	assert.equal(
		state.requestLog.some((entry) => entry.includes("/member-directory")),
		false,
	);

	state.orgs = [{ id: ORG_A, name: "Org Alpha", is_admin: true }];
	state.members = [
		{ user_id: USER_A.user_id, email: USER_A.email, is_admin: true },
		{ user_id: USER_B.user_id, email: USER_B.email, is_admin: true },
	];
	await page.goto(`/organizations/${ORG_A}/settings`);
	await page
		.getByRole("button", { name: `Make ${USER_A.email} a member` })
		.click();
	state.requestLog.length = 0;
	await page
		.getByRole("dialog", { name: "Change role" })
		.getByRole("button", { name: "Change role", exact: true })
		.click();
	await page.getByLabel("Email address").waitFor();
	// The sign-in form loads its CAPTCHA configuration; wait for it so the log is complete.
	await page.getByLabel("I’m not a robot").waitFor();
	assert.equal(new URL(page.url()).pathname, "/");
	assert.deepEqual(state.requestLog, [
		`POST /v1/organizations/${ORG_A}/members/${USER_A.user_id}/role`,
		"GET /v1/me",
		"GET /v1/captcha",
	]);

	// 8. Joining requires a live session and a single explicit confirmation.
	state.currentUser = USER_A;
	const inviteTab = await context.newPage();
	const joinOffer = inviteTab.getByRole("button", {
		name: "Accept invitation from Design team",
	});
	const confirmJoin = inviteTab
		.getByRole("dialog", { name: "Accept invitation" })
		.getByRole("button", { name: "Accept invitation", exact: true });
	await inviteTab.goto("/invites");
	const offers = inviteTab.getByRole("table", {
		name: "Invitations",
		exact: true,
	});
	for (const name of [
		"Organization",
		"Invited by",
		"Role",
		"Expires",
		"Actions",
	]) {
		await offers.getByRole("columnheader", { name, exact: true }).waitFor();
	}
	const offer = offers.getByRole("row").filter({ has: joinOffer });
	const decline = offer.getByRole("button", {
		name: "Decline invitation from Design team",
	});
	for (const width of [375, 320]) {
		await inviteTab.setViewportSize({ width, height: 740 });
		for (const name of [
			/Design team/,
			/bob@example\.test/,
			/member/i,
			/2026/,
		]) {
			await offer
				.getByRole("cell", { name })
				.filter({ hasNot: joinOffer })
				.waitFor();
		}
		await decline.waitFor();
		await assertTableFits(offer, width);
	}
	await joinOffer.focus();
	await inviteTab.keyboard.press("Tab");
	await decline.and(inviteTab.locator(":focus")).waitFor();
	await inviteTab.keyboard.press("Enter");
	await inviteTab.getByRole("dialog", { name: "Decline invitation" }).waitFor();
	await inviteTab.keyboard.press("Escape");
	await decline.and(inviteTab.locator(":focus")).waitFor();
	await joinOffer.click();
	state.currentUser = null;
	const expired = inviteTab.waitForResponse(
		`${origin}/v1/me/invitations/${INV_ALICE}/accept`,
	);
	await confirmJoin.click();
	assert.equal((await expired).status(), 401);
	await inviteTab.getByLabel("Email address").waitFor();

	state.currentUser = USER_A;
	await inviteTab.goto("/invites");
	await joinOffer.click();
	await confirmJoin.evaluate((button) => {
		button.click();
		button.click();
	});
	const inbox = inviteTab.getByRole("region", { name: "Pending invitations" });
	await inbox.getByText("No pending invitations.").waitFor();
	await inbox.getByRole("link", { name: "Design team" }).waitFor();
	await inviteTab.waitForFunction(() =>
		Boolean(
			document.activeElement?.closest('[aria-label="Pending invitations"]'),
		),
	);
	assert.equal(state.acceptCalls, 1);
	assert.equal(await joinOffer.count(), 0);
	await inviteTab.goto("/");
	await inviteTab
		.getByRole("table", { name: "Active organizations" })
		.getByRole("link", { name: "Design team" })
		.waitFor();
	await inviteTab.close();

	state.notifications = [];
	await page.goto("/notifications");
	for (const [tab, message] of [
		["Active", "No active notifications."],
		["Dismissed", "No dismissed notifications."],
		["All", "No notifications yet."],
	]) {
		await page.getByRole("tab", { name: tab, exact: true }).click();
		await notificationTable
			.getByRole("cell", { name: message, exact: true })
			.waitFor();
		assert.deepEqual(
			await notificationTable.getByRole("columnheader").allTextContents(),
			["Notification", "Organization", "Received", "Status", "Actions"],
		);
		assert.equal(await notificationTable.getByRole("button").count(), 0);
	}

	// 9. An email link exchanges once without a button; a new link recovers from rate limiting.
	state.currentUser = USER_A;
	state.orgs = [{ id: ORG_A, name: "Org Alpha", is_admin: true }];
	await page.goto(projectSettingsPath);
	await projectName.fill("Alice's private draft");

	const tab2 = await context.newPage();
	state.confirmCalls = 0;
	state.confirmStatus = 429;
	await tab2.goto(`/sign-in?next=invites#${"b".repeat(64)}`);
	await tab2
		.getByRole("alert")
		.getByText(/Too many requests/i)
		.waitFor();

	state.confirmCalls = 0;
	state.confirmStatus = 200;
	await tab2.goto(`/sign-in?next=invites#${"c".repeat(64)}`);
	await tab2.getByText(USER_B.email, { exact: true }).waitFor();
	await tab2.waitForURL(`${origin}/invites`);
	assert.equal(state.confirmCalls, 1);

	await page.getByText(USER_B.email, { exact: true }).waitFor();
	assert.equal(await projectName.inputValue(), "My Unsaved Draft");
	assert.ok(await saveProject.isDisabled());

	await page.getByRole("button", { name: `Profile: ${USER_B.email}` }).click();
	await page.getByRole("menuitem", { name: "Sign out" }).click();
	await page.getByLabel("Email address").waitFor();
	assert.equal(new URL(page.url()).pathname, "/");
	await tab2.getByLabel("Email address").waitFor();

	await page.getByLabel("Email address").fill("bad@invalid");
	const sendEmail = page.getByRole("button", { name: "Send sign-in email" });
	assert.ok(await sendEmail.isDisabled(), "The CAPTCHA gates the request");
	await page.getByLabel("I’m not a robot").check();
	await sendEmail.click();
	await page.getByRole("alert").getByText("Check the email address").waitFor();
	// The server spent the token, so the form asks for a fresh check.
	assert.ok(!(await page.getByLabel("I’m not a robot").isChecked()));
	await page.getByLabel("Email address").fill("alice@example.test");
	assert.equal(await page.getByRole("alert").count(), 0);
	await page.getByLabel("I’m not a robot").check();
	await sendEmail.click();
	await page.getByRole("heading", { name: "Check your inbox" }).waitFor();
	await page.waitForFunction(
		() => document.activeElement?.getAttribute("name") === "code",
	);
	await page.getByRole("button", { name: "Back to email" }).focus();
	await page.keyboard.press("Enter");
	await page.waitForFunction(
		() => document.activeElement?.getAttribute("name") === "email",
	);

	await tab2.close();
	await checkEmailChange(browser);

	console.log(
		"PASS: project recovery, session metadata, notification invitations, self-leave, cross-tab sign-in, email change, CSRF and keyboard focus",
	);
} finally {
	await browser.close();
	server.stop(true);
}

async function checkEmailChange(browser) {
	// A settings link is stripped before identity resolves and never
	// survives sign-in, refresh or a rejected confirmation.
	const settings = await browser.newPage({
		baseURL: origin,
		locale: "en-US",
		timezoneId: "UTC",
	});
	const token = "d".repeat(64);
	const link = `/account/settings#email-change=${token}`;
	const confirmURL = `${origin}/v1/me/email/confirm`;
	const confirmations = () =>
		state.requestLog.filter((entry) => entry === "POST /v1/me/email/confirm");
	state.holdMe = Promise.withResolvers();
	await settings.goto(link);
	await settings.getByText("Checking your session…").waitFor();
	assert.equal(settings.url(), `${origin}/account/settings`);
	state.holdMe.resolve();
	state.holdMe = null;
	await settings
		.getByRole("alert")
		.getByText(/browser where you requested the email change/)
		.waitFor();
	assert.equal(confirmations().length, 0);

	state.currentUser = USER_A;
	const expiry = new Date();
	expiry.setUTCDate(expiry.getUTCDate() + 1);
	expiry.setUTCHours(16, 30, 59, 0);
	const pending = {
		email: "new@example.test",
		expires_at: expiry.toISOString(),
		requested_in_this_session: true,
	};
	state.pendingEmailChange = pending;
	await settings.reload();
	const confirmationCode = settings.getByRole("textbox", {
		name: "Confirmation code",
	});
	await confirmationCode.waitFor();
	assert.equal(confirmations().length, 0);
	await settings.getByText(/The link and code expire at 4:30\sPM\./).waitFor();
	assert.equal(await confirmationCode.getAttribute("inputmode"), "numeric");
	const confirmEmail = settings.getByRole("button", {
		name: "Confirm email change",
	});
	await confirmationCode.fill("01234");
	assert.ok(await confirmEmail.isDisabled());
	await confirmationCode.fill("01234x");
	assert.ok(await confirmEmail.isDisabled());

	state.emailChangeStatus = 429;
	const limited = settings.waitForResponse(confirmURL);
	await settings.goto(link);
	const linkRequest = (await limited).request();
	assert.deepEqual(linkRequest.postDataJSON(), { token });
	await settings
		.getByRole("alert")
		.getByText(/Wait 15 minutes/)
		.waitFor();
	assert.equal(settings.url(), `${origin}/account/settings`);
	assert.equal(confirmations().length, 1);
	assert.ok(!state.requestLog.some((entry) => entry.includes(token)));
	await settings.reload();
	await confirmationCode.fill("012345");
	assert.equal(confirmations().length, 1);
	state.emailChangeStatus = 204;
	const byCode = settings.waitForResponse(confirmURL);
	await confirmEmail.click();
	assert.deepEqual((await byCode).request().postDataJSON(), { code: "012345" });
	const success = settings
		.getByRole("status")
		.getByText(/Sign-in email updated/);
	await success.waitFor();
	await settings
		.getByRole("button", { name: `Profile: ${pending.email}` })
		.waitFor();
	assert.equal(settings.url(), `${origin}/account/settings`);
	assert.equal(confirmations().length, 2);
	await settings.reload();
	await settings.getByLabel("New sign-in email").waitFor();
	assert.equal(await success.count(), 0);

	// Opening the message in a fresh document confirms once without a click.
	state.currentUser = USER_B;
	state.pendingEmailChange = pending;
	await settings.goto("/");
	const byLink = settings.waitForResponse(confirmURL);
	await settings.goto(link);
	assert.deepEqual((await byLink).request().postDataJSON(), { token });
	await success.waitFor();
	await settings
		.getByRole("button", { name: `Profile: ${pending.email}` })
		.waitFor();
	assert.equal(settings.url(), `${origin}/account/settings`);
	assert.equal(confirmations().length, 3);
	await settings.close();
}
