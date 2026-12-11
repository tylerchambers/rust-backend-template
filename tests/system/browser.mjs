import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { createRequire } from "node:module";
import { passCaptcha } from "./captcha.mjs";
import { origin, signInEmail } from "./mail.mjs";
import { checkTenantAccess } from "./tenant.mjs";

// The SDK owns the pinned browser-test dependency; this is an application journey.
const require = createRequire(
	new URL("../../sdk/package.json", import.meta.url),
);
const { chromium } = require("playwright");

async function assertFitsViewport(page) {
	assert.ok(
		await page.evaluate(
			() => document.documentElement.scrollWidth <= window.innerWidth,
		),
		"Page should not require horizontal scrolling",
	);
}

const browser = await chromium.launch({ headless: true });
try {
	const context = await browser.newContext({ baseURL: origin });
	const cspViolations = [];
	context.on("page", (tab) => {
		tab.on("console", (message) => {
			if (
				message.type() === "error" &&
				/Content Security Policy/i.test(message.text())
			) {
				cspViolations.push(message.text());
			}
		});
	});
	const page = await context.newPage();
	const openReplacement = async (tab, fragment) => {
		await tab.evaluate((value) => {
			location.hash = value;
		}, fragment);
		await tab.waitForFunction(() => location.hash === "");
	};
	await page.goto("/");
	const email = `${randomUUID()}@example.test`;
	await page.getByLabel("Email address").fill(email);
	await passCaptcha(page);
	const requested = page.waitForResponse((response) =>
		response.url().endsWith("/v1/auth/request"),
	);
	await page.getByRole("button", { name: "Send sign-in email" }).click();
	assert.equal((await requested).status(), 202);
	await page.getByRole("heading", { name: "Check your inbox" }).waitFor();
	const {
		url: login,
		code: loginCode,
		text: welcome,
	} = await signInEmail(email, "Welcome to Project desk");
	assert.match(welcome, /create your (?:Project desk )?account/i);
	// A plain email preview fetch has no fragment or JavaScript and must not spend the link.
	assert.equal((await page.request.get(login.href)).status(), 200);
	assert.equal((await page.request.get("/v1/me")).status(), 401);
	const scannerTab = await context.newPage();
	await scannerTab.goto("/sign-in");
	await scannerTab
		.getByText("Open the full sign-in link from your email.")
		.waitFor();
	await scannerTab.setViewportSize({ width: 320, height: 720 });
	await assertFitsViewport(scannerTab);
	await scannerTab.keyboard.press("Tab");
	await scannerTab.keyboard.press("Enter");
	assert.ok(
		await scannerTab
			.getByRole("main")
			.evaluate((el) => el === document.activeElement),
	);
	const rejected = scannerTab.waitForResponse(`${origin}/v1/auth/confirm`);
	await openReplacement(scannerTab, "0".repeat(64));
	assert.equal((await rejected).status(), 401);
	await scannerTab
		.getByRole("alert")
		.getByText(/invalid or has expired/i)
		.waitFor();
	await scannerTab.getByRole("link", { name: "Sign in another way" }).click();
	await scannerTab.getByLabel("Email address").waitFor();
	await scannerTab.close();
	assert.equal((await page.request.get("/v1/auth/sessions")).status(), 401);
	const confirmationResponse = page.waitForResponse((response) =>
		response.url().endsWith("/v1/auth/confirm"),
	);
	await page.goto(login.href);
	const response = await confirmationResponse;
	assert.equal(response.status(), 200);
	await page.getByText(email, { exact: true }).waitFor();
	assert.equal(new URL(page.url()).pathname, "/");
	assert.equal((await page.request.get("/v1/auth/sessions")).status(), 200);
	const cookies = await page.context().cookies();
	const session = cookies.find((cookie) => cookie.name === "__Host-session");
	assert.ok(session?.httpOnly && session.secure && session.sameSite === "Lax");
	const csrfCookie = cookies.find((cookie) => cookie.name === "__Host-csrf");
	assert.ok(
		csrfCookie &&
			!csrfCookie.httpOnly &&
			csrfCookie.secure &&
			csrfCookie.sameSite === "Strict",
	);
	const post = async (path, body, includeCsrf = true) =>
		page.evaluate(
			async ({ path, body, includeCsrf }) => {
				const csrf = document.cookie
					.split("; ")
					.find((part) => part.startsWith("__Host-csrf="))
					?.slice("__Host-csrf=".length);
				const headers = { "content-type": "application/json" };
				if (includeCsrf) headers["x-csrf-token"] = csrf ?? "";
				const response = await fetch(path, {
					method: "POST",
					headers,
					body: JSON.stringify(body),
				});
				return { status: response.status, text: await response.text() };
			},
			{ path, body, includeCsrf },
		);
	const table = page.getByRole("table", { name: "Active organizations" });
	await table.getByText("No organizations yet.").waitFor();
	assert.equal(
		await page.getByRole("button", { name: "View archived" }).count(),
		0,
	);
	await page.getByRole("link", { name: "New organization" }).click();
	await page.waitForURL(`${origin}/organizations/new`);
	await page.getByLabel("Organization name").fill("Browser tenant");
	const organization = page.waitForResponse(
		(response) =>
			response.request().method() === "POST" &&
			response.url().endsWith("/v1/organizations"),
	);
	await page.getByRole("button", { name: "Create organization" }).click();
	const created = await organization;
	assert.equal(created.status(), 201);
	const { id: org } = await created.json();
	const organizationCrumb = (tab) =>
		tab
			.getByRole("navigation", { name: "Breadcrumb" })
			.locator(`a[href$="/organizations/${org}"]`);
	await page.waitForURL(`${origin}/`);
	await table
		.getByRole("row", { name: "Browser tenant", exact: true })
		.waitFor();
	await table
		.getByRole("link", { name: "Browser tenant", exact: true })
		.click();
	const projectsTable = page.getByRole("table", { name: "Projects" });
	await projectsTable.getByText("No projects yet.").waitFor();
	assert.equal(
		await page.getByRole("main").getByText("Admin", { exact: true }).count(),
		0,
	);
	await page.getByRole("link", { name: "New project" }).click();
	await page.waitForURL(`${origin}/organizations/${org}/projects/new`);
	await page.getByRole("link", { name: "Cancel" }).click();
	await projectsTable.waitFor();
	await page.getByRole("link", { name: "New project" }).click();
	await page.getByLabel("Project name").fill("First project");
	const projectsUrl = `${origin}/v1/organizations/${org}/projects`;
	const firstProject = page.waitForResponse(
		(response) =>
			response.url() === projectsUrl && response.request().method() === "POST",
	);
	await page.getByRole("button", { name: "Create project" }).click();
	const projectResponse = await firstProject;
	assert.equal(projectResponse.status(), 201);
	const { id: projectId } = await projectResponse.json();
	await page.waitForURL(`${origin}/organizations/${org}`);
	await projectsTable.getByRole("link", { name: "First project" }).click();
	const projectSettingsLink = { name: "Project settings", exact: true };
	await page.getByRole("link", projectSettingsLink).click();
	const projectName = page.getByLabel("Project name");
	const saveProject = page.getByRole("button", { name: "Save changes" });
	await projectName.fill("Renamed project");
	const otherTab = await context.newPage();
	await otherTab.goto(page.url());
	await otherTab.getByLabel("Project name").fill("Another editor's project");
	await otherTab.getByRole("button", { name: "Save changes" }).click();
	await otherTab
		.getByRole("heading", {
			name: "Another editor's project settings",
			level: 1,
		})
		.waitFor();
	await saveProject.click();
	await page
		.getByRole("alert")
		.getByText("Current name: Another editor's project")
		.waitFor();
	assert.equal(await projectName.inputValue(), "Renamed project");
	await page.getByRole("button", { name: "Keep my draft" }).click();
	// Hold the write until the editor unmounts and its replacement list has refetched.
	const pendingRename = Promise.withResolvers();
	await page.route(
		`${projectsUrl}/*`,
		(route) => pendingRename.resolve(route),
		{
			times: 1,
		},
	);
	await saveProject.click();
	const timeout = setTimeout(() => {
		pendingRename.reject(new Error("Timed out waiting for the project PATCH"));
	}, 5000);
	const renameRoute = await pendingRename.promise.finally(() =>
		clearTimeout(timeout),
	);
	assert.equal(renameRoute.request().method(), "PATCH");
	const listRefetched = page.waitForResponse(projectsUrl);
	await organizationCrumb(page).click();
	await (await listRefetched).finished();
	await page
		.getByRole("region", { name: "Organization projects" })
		.and(page.locator('[aria-busy="false"]'))
		.getByRole("cell", { name: "Another editor's project", exact: true })
		.waitFor();
	await renameRoute.continue();
	const renamed = { name: "Renamed project", exact: true };
	await projectsTable.getByRole("link", renamed).click();
	await page.waitForURL(`${origin}/organizations/${org}/projects/${projectId}`);
	await page.reload();
	await page.getByRole("heading", renamed).waitFor();
	await organizationCrumb(page).click();
	await projectsTable.getByRole("link", renamed).waitFor();
	const invitePath = `/v1/organizations/${org}/invitations`;
	const invitee = `${randomUUID()}@example.test`;
	assert.equal(
		(await post(invitePath, { email: invitee, is_admin: false }, false)).status,
		403,
	);
	const settingsLink = { name: "Organization settings", exact: true };
	await page.getByRole("link", settingsLink).click();
	await page.waitForURL(`${origin}/organizations/${org}/settings`);
	await page.reload();
	const inviteMember = page.getByRole("link", { name: "Invite member" });
	await inviteMember.click();
	await page.waitForURL(`${origin}/organizations/${org}/invitations/new`);
	await page.getByRole("link", { name: "Cancel" }).click();
	await page.getByRole("table", { name: "Members", exact: true }).waitFor();
	await inviteMember.click();
	await page.getByLabel("Recipient email").fill(invitee);
	await passCaptcha(page);
	await page.getByRole("button", { name: "Review invitation" }).click();
	const sent = page.waitForResponse(
		(response) =>
			response.request().method() === "POST" &&
			response.url().endsWith(invitePath),
	);
	await page
		.getByRole("dialog", { name: "Send invitation" })
		.getByRole("button", { name: "Send invitation", exact: true })
		.click();
	const invitation = await sent;
	assert.equal(invitation.status(), 201);
	assert.deepEqual(invitation.request().postDataJSON(), {
		email: invitee,
		is_admin: false,
	});
	const { id: invitationId } = await invitation.json();
	const pendingInvite = page
		.getByRole("table", { name: "Invitations" })
		.getByRole("row")
		.filter({ hasText: invitee });
	await pendingInvite.getByText("pending").waitFor();
	await pendingInvite.getByRole("button", { name: /Revoke/ }).click();
	await page
		.getByRole("dialog", { name: "Revoke invitation" })
		.getByRole("button", { name: "Cancel" })
		.click();
	await pendingInvite.getByText("pending").waitFor();
	assert.equal(
		(await post("/v1/auth/confirm", { token: login.hash.slice(1) })).status,
		401,
	);
	assert.equal(
		(await post("/v1/auth/confirm", { email, code: loginCode })).status,
		401,
	);
	assert.equal(
		(await post("/v1/auth/request", { email, redirect: "https://evil.test" }))
			.status,
		422,
	);
	const adminContext = await browser.newContext({
		baseURL: origin,
		viewport: { width: 320, height: 720 },
		storageState: await context.storageState(),
	});
	const workspaceTab = await context.newPage();
	await workspaceTab.goto("/");
	const adminOrganization = workspaceTab.getByRole("link", {
		name: "Browser tenant",
		exact: true,
	});
	await adminOrganization.waitFor();
	await workspaceTab.getByRole("link", { name: "New organization" }).click();
	await workspaceTab.getByLabel("Organization name").fill("Admin's draft");
	const invited = await signInEmail(
		invitee,
		"Welcome to Project desk — join Browser tenant",
		"?next=invites",
	);
	assert.ok(
		invited.text.includes(email),
		"The invitation identifies the inviter",
	);
	assert.match(invited.text, /create your (?:Project desk )?account/i);
	const recipientPath = `/v1/me/invitations/${invitationId}`;
	for (const action of ["accept", "decline"]) {
		const denied = await post(`${recipientPath}/${action}`);
		assert.equal(denied.status, 404);
		assert.deepEqual(JSON.parse(denied.text), { code: "not_found" });
	}
	assert.deepEqual(
		await (await page.request.get("/v1/me/invitations")).json(),
		[],
	);
	const beforeSwitch = await page.request.get("/v1/me");
	assert.equal(beforeSwitch.status(), 200);
	assert.equal((await beforeSwitch.json()).email, email);
	await page.goto(invited.url.href);
	await page.getByText(invitee, { exact: true }).waitFor();
	await page.waitForURL(`${origin}/invites`);
	// A still-open workspace must discard the previous account's data and forms.
	await workspaceTab.getByText(invitee, { exact: true }).waitFor();
	assert.equal(
		await workspaceTab.getByLabel("Organization name").inputValue(),
		"",
	);
	await workspaceTab.getByRole("link", { name: "Cancel" }).click();
	await workspaceTab
		.getByText("No organizations yet.", { exact: true })
		.waitFor();
	assert.equal(await adminOrganization.count(), 0);
	await workspaceTab.close();
	const organizationPath = `/v1/organizations/${org}`;
	assert.equal((await page.request.get(organizationPath)).status(), 403);
	const notices = async () =>
		(await page.request.get("/v1/me/notifications")).json();
	assert.ok(
		(await notices()).some(
			(row) =>
				row.kind === "invitation.received" && row.subject_id === invitationId,
		),
	);
	const offers = page.getByRole("region", { name: "Pending invitations" });
	const invitationRow = offers
		.getByRole("table", { name: "Invitations" })
		.getByRole("row", { name: /Browser tenant/ });
	await invitationRow.getByRole("cell", { name: email, exact: true }).waitFor();
	const accept = invitationRow.getByRole("button", {
		name: "Accept invitation from Browser tenant",
	});
	assert.equal(await accept.textContent(), "Accept");
	assert.equal(
		await invitationRow
			.getByRole("button", { name: "Decline invitation from Browser tenant" })
			.textContent(),
		"Decline",
	);
	await accept.click();
	const join = page.getByRole("dialog", { name: "Accept invitation" });
	await join.getByRole("button", { name: "Cancel" }).click();
	assert.equal((await page.request.get(organizationPath)).status(), 403);
	await accept.click();
	const accepted = page.waitForResponse(`${origin}${recipientPath}/accept`);
	await join.getByRole("button", { name: "Accept invitation" }).click();
	const joined = await accepted;
	assert.equal(joined.status(), 204);
	assert.equal(joined.request().postData(), null);
	await offers.getByText("No pending invitations.").waitFor();
	assert.ok(
		!(await notices()).some(
			(row) =>
				row.kind === "invitation.received" && row.subject_id === invitationId,
		),
	);
	const dismissed = await (
		await page.request.get("/v1/me/notifications?filter=dismissed")
	).json();
	const history = dismissed.filter((row) => row.subject_id === invitationId);
	assert.deepEqual(
		history.map((row) => [row.kind, row.state, row.payload.outcome]),
		[["invitation.received", "dismissed", "accepted"]],
	);
	await offers
		.getByRole("link", { name: "Browser tenant", exact: true })
		.click();
	await page.waitForURL(`${origin}/organizations/${org}`);
	const memberships = await (
		await page.request.get("/v1/organizations")
	).json();
	assert.ok(
		memberships.some(
			(membership) => membership.id === org && membership.is_admin === false,
		),
	);
	await projectsTable.getByRole("link", renamed).click();
	await page.waitForURL(`${origin}/organizations/${org}/projects/${projectId}`);
	await page.getByRole("heading", renamed).waitFor();
	await organizationCrumb(page).click();
	await page.getByRole("link", { name: "New project" }).click();
	await page.getByLabel("Project name").fill("Member project");
	await page.getByRole("button", { name: "Create project" }).click();
	await projectsTable.getByRole("link", { name: "Member project" }).click();
	await page.getByRole("link", projectSettingsLink).click();
	await projectName.fill("Member's update");
	await saveProject.click();
	await page
		.getByRole("heading", { name: "Member's update settings", level: 1 })
		.waitFor();
	await organizationCrumb(page).click();
	await projectsTable.getByRole("link", { name: "Member's update" }).waitFor();
	await page.getByRole("link", settingsLink).click();
	const me = await (await page.request.get("/v1/me")).json();
	const roster = page.getByRole("region", { name: "Organization members" });
	await roster.getByText("You", { exact: true }).waitFor();
	const general = page.getByRole("region", { name: "General", exact: true });
	await general.getByText("Browser tenant", { exact: true }).waitFor();
	assert.equal(await general.getByRole("textbox").count(), 0);
	assert.equal(
		await page.getByRole("button", { name: "Save changes" }).count(),
		0,
	);
	assert.equal(
		await page.getByRole("button", { name: "Archive organization" }).count(),
		0,
	);
	assert.equal(await roster.getByText(me.user_id).count(), 0);
	assert.equal(await roster.getByText(email, { exact: true }).count(), 0);
	assert.equal(await inviteMember.count(), 0);
	assert.equal(
		await page.getByRole("table", { name: "Invitations" }).count(),
		0,
	);
	assert.equal(
		await page.getByRole("tab", { name: "Audit events" }).count(),
		0,
	);
	await page.goto(`/organizations/${org}/invitations/new`);
	await page
		.getByRole("navigation", { name: "Breadcrumb" })
		.getByRole("link", { name: "Settings" })
		.waitFor();
	assert.equal(await page.getByLabel("Recipient email").count(), 0);
	await checkTenantAccess({
		adminContext,
		memberContext: context,
		origin,
		org,
		invitee,
		invitationId,
		projectId,
	});
	const adminPage = await adminContext.newPage();
	await adminPage.goto(`/organizations/${org}`);
	const projectLinks = adminPage
		.getByRole("table", { name: "Projects" })
		.getByRole("link");
	await projectLinks.first().waitFor();
	await assertFitsViewport(adminPage);
	await adminPage.getByRole("link", settingsLink).click();
	await adminPage
		.getByRole("heading", { name: "Members", exact: true })
		.waitFor();
	assert.equal(
		await adminPage.getByText("Audit events", { exact: true }).count(),
		0,
	);
	assert.equal(await adminPage.getByText(me.user_id).count(), 0);
	await adminPage
		.getByRole("table", { name: "Invitations" })
		.getByRole("row")
		.filter({ hasText: invitee })
		.getByText("accepted")
		.waitFor();
	await assertFitsViewport(adminPage);
	const header = adminPage.getByRole("banner");
	const profile = header.getByRole("button", { name: `Profile: ${email}` });
	const menu = adminPage.getByRole("menu");
	const sessions = adminPage.getByRole("region", {
		name: "Sessions",
		exact: true,
	});
	assert.equal(await sessions.count(), 0);
	await profile.click();
	await menu.getByRole("menuitem", { name: "Account settings" }).click();
	await adminPage.waitForURL(`${origin}/account/settings`);
	await adminPage.reload();
	await adminPage
		.getByRole("heading", { level: 1, name: "Account settings" })
		.waitFor();
	assert.equal(
		await adminPage
			.getByRole("region", { name: "Organization members" })
			.count(),
		0,
	);
	await sessions.getByText("Current session", { exact: true }).waitFor();
	assert.equal(
		await sessions.getByRole("button", { name: "Load more sessions" }).count(),
		0,
	);
	await sessions
		.getByRole("button", { name: "Revoke current session" })
		.waitFor();
	await sessions.getByText(/Chrome/).waitFor();
	await sessions.getByText("Location unavailable").waitFor();
	assert.equal(
		await sessions
			.getByRole("button", { name: "Rotate current session" })
			.count(),
		0,
	);
	await assertFitsViewport(adminPage);
	await adminPage.goBack();
	await organizationCrumb(adminPage).click();
	await projectLinks.first().waitFor();
	await profile.click();
	await menu.getByRole("menuitem", { name: "Sign out" }).click();
	await adminPage.getByLabel("Email address").waitFor();
	await adminPage.waitForURL(`${origin}/`);
	assert.equal(await profile.count(), 0);
	assert.equal(await adminPage.getByText("Renamed project").count(), 0);
	assert.deepEqual(cspViolations, [], "Unexpected CSP violations");
	console.log(
		"PASS: link sign-in, cross-tab account switch, notification join, tenant access, project editing and session details",
	);
} finally {
	await browser.close();
}
