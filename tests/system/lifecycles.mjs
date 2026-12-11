import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { captchaHeaders, passCaptcha } from "./captcha.mjs";
import { mailText, origin, signInEmail } from "./mail.mjs";

const require = createRequire(
	new URL("../../sdk/package.json", import.meta.url),
);
const { chromium } = require("playwright");

async function signIn(page, email, subject = "Welcome to Project desk") {
	await page.goto("/");
	await page.getByLabel("Email address").fill(email);
	await passCaptcha(page);
	await page.getByRole("button", { name: "Send sign-in email" }).click();
	const { url } = await signInEmail(email, subject);
	await page.goto(url.href);
	await page.getByRole("button", { name: `Profile: ${email}` }).waitFor();
}

async function requestEmailChange(page, email) {
	await page.goto("/account/settings");
	await page.getByLabel("New sign-in email").waitFor();
	assert.equal(await page.getByLabel("Confirmation code").count(), 0);
	await page.getByLabel("New sign-in email").fill(email);
	await passCaptcha(page);
	await page.getByRole("button", { name: "Send confirmation email" }).click();
	await page.getByLabel("Confirmation code").waitFor();
	const text = await mailText(email, "Confirm your new sign-in email");
	assert.ok(
		text.includes("don’t share the code"),
		"The email’s safety warning must survive UTF-8 delivery",
	);
	const link = /^https?:\/\/\S+/m.exec(text)?.[0];
	assert.ok(link, "Missing email change link");
	const url = new URL(link);
	assert.equal(url.origin, origin);
	assert.equal(url.pathname, "/account/settings");
	assert.equal(url.search, "");
	assert.ok(/^#email-change=[a-f0-9]{64}$/.test(url.hash));
	const code = /^Or enter this code in Account settings: ([0-9]{6})\r?$/m.exec(
		text,
	)?.[1];
	assert.ok(code, "Missing six-digit email change code");
	return { url, code };
}

async function post(page, path, data, status) {
	const csrf = (await page.context().cookies()).find(
		(cookie) => cookie.name === "__Host-csrf",
	);
	assert.ok(csrf);
	const response = await page.request.post(path, {
		headers: {
			Origin: origin,
			"x-csrf-token": csrf.value,
			...captchaHeaders(path),
		},
		data,
	});
	assert.equal(response.status(), status, path);
	return response;
}

async function confirm(page, trigger, label = trigger) {
	await page.getByRole("button", { name: trigger, exact: true }).click();
	await page
		.getByRole("dialog")
		.getByRole("button", { name: label, exact: true })
		.click();
}

const browser = await chromium.launch({ headless: true });
try {
	const adminContext = await browser.newContext({ baseURL: origin });
	const admin = await adminContext.newPage();
	const member = await browser.newPage({ baseURL: origin });
	const memberEmail = `${crypto.randomUUID()}@example.test`;
	const adminEmail = `${crypto.randomUUID()}@example.test`;
	await signIn(admin, adminEmail);
	await signIn(member, memberEmail);
	const { user_id: memberId } = await (
		await member.request.get("/v1/me")
	).json();
	const { id: org } = await (
		await post(admin, "/v1/organizations", { name: "Lifecycle workspace" }, 201)
	).json();
	const base = `/v1/organizations/${org}`;
	const projects = `${base}/projects`;
	const { id: project } = await (
		await post(admin, projects, { name: "Index Needle" }, 201)
	).json();
	await post(admin, projects, { name: "Different project" }, 201);
	async function invitation() {
		const { id } = await (
			await post(
				admin,
				`${base}/invitations`,
				{ email: memberEmail, is_admin: false },
				201,
			)
		).json();
		const challenge = await signInEmail(
			memberEmail,
			"You’re invited to join Lifecycle workspace",
			"?next=invites",
		);
		assert.ok(
			challenge.text.includes(adminEmail),
			"The invitation identifies the inviter",
		);
		assert.match(challenge.text, /sign in/i);
		assert.ok(
			challenge.text.includes(`${origin}/invites`),
			"Code users need a way to open Invitations without following the token link",
		);
		assert.doesNotMatch(
			challenge.text,
			/create your (?:Project desk )?account/i,
		);
		return { id, ...challenge };
	}

	await member.getByRole("button", { name: `Profile: ${memberEmail}` }).click();
	await member.getByRole("menuitem", { name: "Sign out" }).click();
	await member.getByLabel("Email address").waitFor();
	let emailRequests = 0;
	member.on("request", (request) => {
		if (
			request.method() === "POST" &&
			new URL(request.url()).pathname === "/v1/auth/request"
		) {
			emailRequests++;
		}
	});
	const first = await invitation();
	// Use the invitation's code in a signed-out browser without requesting another email.
	await member.goto("/invites");
	await member.getByRole("button", { name: "Enter a code" }).click();
	const address = member.getByLabel("Email address");
	const code = member.getByLabel("Sign-in code");
	const submit = member.getByRole("button", { name: "Sign in", exact: true });
	await member.waitForFunction(
		() => document.activeElement?.getAttribute("name") === "email",
	);
	await address.fill(adminEmail);
	await code.fill(first.code);
	const wrongAddress = member.waitForResponse(`${origin}/v1/auth/confirm`);
	await submit.click();
	assert.equal((await wrongAddress).status(), 401);
	await member
		.getByRole("alert")
		.getByText(/invalid or has expired/i)
		.waitFor();
	assert.equal((await member.request.get("/v1/me")).status(), 401);
	await address.fill(memberEmail);
	const confirmed = member.waitForResponse(`${origin}/v1/auth/confirm`);
	await submit.click();
	const response = await confirmed;
	assert.equal(response.status(), 200);
	assert.deepEqual(response.request().postDataJSON(), {
		email: memberEmail,
		code: first.code,
	});
	await member
		.getByRole("heading", { name: "Invitations", exact: true })
		.waitFor();
	assert.equal(new URL(member.url()).pathname, "/invites");
	assert.equal(emailRequests, 0);
	assert.equal((await member.request.get(base)).status(), 403);
	await post(
		member,
		"/v1/auth/confirm",
		{ token: first.url.hash.slice(1) },
		401,
	);
	await post(
		member,
		"/v1/auth/confirm",
		{ email: memberEmail, code: first.code },
		401,
	);
	const firstPath = `/v1/me/invitations/${first.id}`;
	await member.goto("/");
	await member.getByRole("button", { name: "Notifications, 1 active" }).click();
	const popover = member.getByRole("dialog");
	assert.equal(
		await popover
			.getByRole("button", { name: /Accept invitation|Decline invitation/ })
			.count(),
		0,
	);
	await popover
		.getByRole("link", {
			name: `${adminEmail} invited you to Lifecycle workspace`,
		})
		.click();
	await member.waitForURL(`${origin}/invites`);
	await confirm(
		member,
		"Decline invitation from Lifecycle workspace",
		"Decline invitation",
	);
	await member
		.getByRole("button", { name: "Notifications, 0 active" })
		.waitFor();
	await member.goto("/notifications");
	await member.getByRole("tab", { name: "Dismissed", exact: true }).click();
	const declinedNotice = member
		.getByRole("table", { name: "Notifications" })
		.getByRole("row")
		.filter({ hasText: `${adminEmail} invited you to Lifecycle workspace` });
	await declinedNotice.getByText(/^declined$/i).waitFor();
	assert.equal(await declinedNotice.getByRole("link").count(), 0);
	await member.getByRole("button", { name: `Profile: ${memberEmail}` }).click();
	const menu = member.getByRole("menu");
	const entries = await menu.getByRole("menuitem").allTextContents();
	assert.ok(
		entries.indexOf("Invitations") >= 0 &&
			entries.indexOf("Invitations") < entries.indexOf("Account settings"),
	);
	await menu.getByRole("menuitem", { name: "Invitations" }).click();
	await member
		.getByRole("region", { name: "Pending invitations" })
		.getByText("No pending invitations.")
		.waitFor();
	await post(member, `${firstPath}/accept`, undefined, 404);
	await post(member, `${firstPath}/decline`, undefined, 404);
	assert.equal((await member.request.get(base)).status(), 403);
	const next = await invitation();
	await post(member, `/v1/me/invitations/${next.id}/accept`, undefined, 204);

	await member.goto(`/organizations/${org}`);
	const search = member.waitForResponse(
		(response) =>
			new URL(response.url()).pathname === projects &&
			new URL(response.url()).searchParams.has("q"),
	);
	await member
		.getByRole("searchbox", { name: "Search projects" })
		.fill("Ex Nee");
	const matches = await (await search).json();
	assert.deepEqual(
		matches.map((row) => row.id),
		[project],
	);
	await member.getByRole("link", { name: "Index Needle", exact: true }).click();
	await member
		.getByRole("heading", { name: "Index Needle", level: 1 })
		.waitFor();
	assert.equal(
		await member.getByRole("button", { name: "Delete project" }).count(),
		0,
	);
	const detail = `${projects}/${project}`;
	const projectPath = `/organizations/${org}/projects/${project}`;
	const projectSettings = { name: "Project settings", exact: true };
	await member.getByRole("link", projectSettings).click();
	await member.waitForURL(`${origin}${projectPath}/settings`);
	await admin.goto(`${projectPath}/settings`);
	const memberLifecycle = member.getByRole("region", {
		name: "Project lifecycle",
	});
	const archiveProject = memberLifecycle.getByRole("button", {
		name: "Archive project",
	});
	await archiveProject.click();
	const archiveDialog = member.getByRole("dialog", { name: "Archive project" });
	assert.doesNotMatch(await archiveDialog.textContent(), /\bversion\b/i);
	await archiveDialog.getByRole("button", { name: "Cancel" }).click();
	await archiveProject.and(member.locator(":focus")).waitFor();
	const memberName = member.getByLabel("Project name");
	const memberSave = member.getByRole("button", { name: "Save changes" });
	const draft = admin.getByLabel("Project name");
	const saveProject = admin.getByRole("button", { name: "Save changes" });
	let renameRequests = 0;
	admin.on("request", (request) => {
		const path = new URL(request.url()).pathname;
		if (request.method() === "PATCH" && path === detail) renameRequests++;
	});
	for (const conflictOn of ["refetch", "submit"]) {
		const requestsBefore = renameRequests;
		assert.equal(await draft.inputValue(), "Index Needle");
		await draft.fill("Unpublished name");
		await confirm(member, "Archive project");
		await member.getByRole("button", { name: "Restore project" }).waitFor();
		await memberSave.waitFor({ state: "detached" });
		assert.equal(await memberName.inputValue(), "Index Needle");
		assert.ok(!(await memberName.isEditable()));

		if (conflictOn === "refetch") {
			await admin.evaluate(() => window.dispatchEvent(new Event("focus")));
		} else {
			const rejected = admin.waitForResponse(
				(response) =>
					response.request().method() === "PATCH" &&
					new URL(response.url()).pathname === detail,
			);
			await saveProject.click();
			assert.equal((await rejected).status(), 409);
		}
		await admin
			.getByRole("alert")
			.getByText(/This project was archived/)
			.waitFor();
		assert.equal(await draft.inputValue(), "Unpublished name");
		assert.ok(await saveProject.isDisabled());
		assert.equal(
			await admin.getByRole("button", { name: "Keep my draft" }).count(),
			0,
		);
		await admin.getByRole("button", { name: "Restore project" }).waitFor();
		await admin.getByRole("button", { name: "Cancel", exact: true }).click();
		await draft.and(admin.locator(":focus")).waitFor();
		await saveProject.waitFor({ state: "detached" });
		assert.equal(await draft.inputValue(), "Index Needle");
		assert.ok(!(await draft.isEditable()));
		assert.equal(
			renameRequests - requestsBefore,
			conflictOn === "submit" ? 1 : 0,
		);

		await memberLifecycle
			.getByRole("button", { name: "Restore project" })
			.click();
		const restoreDialog = member.getByRole("dialog", {
			name: "Restore project",
		});
		assert.doesNotMatch(await restoreDialog.textContent(), /\bversion\b/i);
		await restoreDialog
			.getByRole("button", { name: "Restore project" })
			.click();
		await memberSave.waitFor();
		assert.ok(await memberName.isEditable());
		await admin.reload();
	}
	assert.equal(
		await admin.getByRole("button", { name: "Delete project" }).count(),
		0,
	);
	await confirm(admin, "Archive project");
	await admin.getByRole("button", { name: "Restore project" }).waitFor();
	await admin.goto(projectPath);
	await admin
		.getByRole("heading", { name: "Index Needle", level: 1 })
		.waitFor();
	await admin.getByText("Archived", { exact: true }).waitFor();
	assert.equal(
		await admin.getByRole("button", { name: "Restore project" }).count(),
		0,
	);
	await admin.getByRole("link", projectSettings).click();
	await admin.getByRole("button", { name: "Restore project" }).waitFor();
	assert.ok(!(await draft.isEditable()));
	assert.equal(await saveProject.count(), 0);
	await admin.goto(`/organizations/${org}`);
	await admin.getByRole("link", { name: "Different project" }).waitFor();
	assert.equal(
		await admin.getByRole("link", { name: "Index Needle" }).count(),
		0,
	);
	await admin.getByRole("button", { name: "View archived" }).click();
	await admin.getByRole("link", { name: "Index Needle" }).waitFor();
	assert.equal(
		await admin.getByRole("link", { name: "Different project" }).count(),
		0,
	);
	await confirm(admin, "Restore project");
	await admin
		.getByRole("link", { name: "Index Needle" })
		.waitFor({ state: "detached" });
	await admin.getByRole("button", { name: "View active" }).click();
	await admin.getByRole("link", { name: "Index Needle" }).waitFor();
	assert.equal(
		await admin.getByRole("button", { name: "View archived" }).count(),
		0,
	);

	await admin.goto(`/organizations/${org}/settings`);
	const general = admin.getByRole("region", { name: "General", exact: true });
	const save = general.getByRole("button", { name: "Save changes" });
	await save.waitFor();
	assert.deepEqual(
		await admin
			.getByRole("main")
			.getByRole("heading", { level: 2 })
			.allTextContents(),
		["General", "Members", "Invitations", "Organization lifecycle"],
	);
	assert.ok(await save.isDisabled());
	await general.getByLabel("Organization name").fill("Renamed workspace");
	await confirm(admin, "Save changes", "Rename organization");
	await admin
		.getByRole("heading", { name: "Renamed workspace settings" })
		.waitFor();
	const archive = admin
		.getByRole("region", { name: "Organization lifecycle" })
		.getByRole("button", { name: "Archive organization" });
	await archive.click();
	await admin
		.getByRole("dialog", { name: "Archive organization" })
		.getByRole("button", { name: "Cancel" })
		.click();
	await archive.and(admin.locator(":focus")).waitFor();
	await confirm(admin, "Archive organization");
	await admin.waitForURL(`${origin}/`);
	assert.deepEqual(
		await (await admin.request.get("/v1/organizations")).json(),
		[],
	);
	await admin.getByRole("button", { name: "View archived" }).click();
	const archived = admin.getByRole("table", { name: "Archived organizations" });
	const archivedRow = archived.getByRole("row", { name: /Renamed workspace/ });
	await archivedRow.waitFor();
	assert.equal((await admin.request.get(projects)).status(), 403);
	await member.goto("/");
	await member.getByRole("button", { name: "View archived" }).click();
	const memberArchive = member.getByRole("table", {
		name: "Archived organizations",
	});
	await memberArchive.getByText("Renamed workspace", { exact: true }).waitFor();
	assert.equal(
		await memberArchive.getByRole("button", { name: "Restore" }).count(),
		0,
	);
	await post(member, `${base}/restore`, undefined, 403);
	await confirm(admin, "Restore", "Restore organization");
	await archivedRow.waitFor({ state: "detached" });
	await admin.getByRole("button", { name: "View active" }).click();
	await admin.getByRole("link", { name: "Renamed workspace" }).waitFor();
	assert.equal(
		await admin.getByRole("button", { name: "View archived" }).count(),
		0,
	);
	await admin.getByRole("link", { name: "Renamed workspace" }).click();
	await admin.getByRole("link", { name: "Different project" }).waitFor();

	await admin.goto("/account/settings");
	await admin
		.getByRole("button", { name: "Delete account", exact: true })
		.waitFor();
	const headings = await admin
		.getByRole("main")
		.getByRole("heading")
		.allTextContents();
	assert.equal(headings.at(-1), "Delete account");
	assert.ok(headings.includes("Sessions"));
	const deleteAccount = admin.getByRole("button", {
		name: "Delete account",
		exact: true,
	});
	const review = admin.getByRole("dialog", { name: "Review account deletion" });
	const blockers = review.getByRole("table", {
		name: "Blocking organizations",
	});
	const shared = blockers.getByRole("row", { name: /Renamed workspace/ });
	await deleteAccount.click();
	await shared.getByRole("link", { name: "Settings", exact: true }).waitFor();
	assert.equal(
		await shared.getByRole("button", { name: "Delete", exact: true }).count(),
		0,
	);
	await admin.keyboard.press("Escape");
	await review.waitFor({ state: "detached" });
	await deleteAccount.and(admin.locator(":focus")).waitFor();
	await deleteAccount.click();
	await shared.getByRole("link", { name: "Settings", exact: true }).click();
	await admin.waitForURL(`${origin}/organizations/${org}/settings`);
	await member.goto(`/organizations/${org}/settings`);
	await confirm(member, "Leave organization");
	await member.waitForURL(`${origin}/`);
	assert.equal((await member.request.get(base)).status(), 403);

	// The only irreversible org action is in account exit, and only for a sole member.
	const { id: archivedSolo } = await (
		await post(
			admin,
			"/v1/organizations",
			{ name: "Archived solo workspace" },
			201,
		)
	).json();
	await post(
		admin,
		`/v1/organizations/${archivedSolo}/archive`,
		undefined,
		204,
	);
	await admin.goto("/account/settings");
	await deleteAccount.click();
	const archivedBlocker = blockers.getByRole("row", {
		name: /Archived solo workspace/,
	});
	await shared.getByRole("link", { name: "Settings" }).waitFor();
	const settingsBox = await shared
		.getByRole("link", { name: "Settings" })
		.boundingBox();
	const deleteBox = await shared
		.getByRole("button", { name: "Delete", exact: true })
		.boundingBox();
	assert.ok(settingsBox && deleteBox);
	const gap = deleteBox.x - (settingsBox.x + settingsBox.width);
	assert.ok(
		gap >= 0 && gap <= 12,
		`Expected adjacent Settings and Delete actions, got ${gap}px`,
	);
	await admin.setViewportSize({ width: 375, height: 740 });
	const modalBox = await review.boundingBox();
	assert.ok(modalBox && modalBox.x >= 0 && modalBox.x + modalBox.width <= 375);
	await archivedBlocker
		.getByRole("button", { name: "Restore organization" })
		.waitFor();
	const purgeDialog = admin.getByRole("dialog", {
		name: "Permanently delete organization",
	});
	await archivedBlocker
		.getByRole("button", { name: "Delete", exact: true })
		.click();
	await purgeDialog.waitFor();
	assert.equal(await admin.getByRole("dialog").count(), 1);
	await purgeDialog.getByRole("button", { name: "Cancel" }).click();
	await archivedBlocker
		.getByRole("button", { name: "Delete", exact: true })
		.and(admin.locator(":focus"))
		.waitFor();
	await archivedBlocker
		.getByRole("button", { name: "Delete", exact: true })
		.click();
	await purgeDialog
		.getByRole("button", { name: "Permanently delete organization" })
		.click();
	await archivedBlocker.waitFor({ state: "detached" });
	await shared.getByRole("button", { name: "Delete", exact: true }).click();
	await purgeDialog
		.getByRole("button", { name: "Permanently delete organization" })
		.click();
	const finalAccountDialog = admin.getByRole("dialog", {
		name: "Permanently delete account",
	});
	await finalAccountDialog.waitFor();
	assert.equal((await admin.request.get("/v1/me")).status(), 200);
	await finalAccountDialog.getByRole("button", { name: "Cancel" }).click();
	assert.deepEqual(
		await (await admin.request.get("/v1/organizations")).json(),
		[],
	);
	assert.deepEqual(
		await (await admin.request.get("/v1/organizations?archived=true")).json(),
		[],
	);

	const newEmail = `${crypto.randomUUID()}@example.test`;
	const change = await requestEmailChange(member, newEmail);
	await member.reload();
	await member.getByLabel("Confirmation code").waitFor();
	assert.equal(await member.getByLabel("New sign-in email").count(), 0);
	await post(
		member,
		"/v1/me/email/request",
		{ email: `${crypto.randomUUID()}@example.test` },
		409,
	);
	// The link cannot be used by a different signed-in account, even when
	// opening it only changes the fragment of an already open settings page.
	const confirmURL = `${origin}/v1/me/email/confirm`;
	const wrongSession = admin.waitForResponse(confirmURL);
	await admin.goto(change.url.href);
	assert.equal((await wrongSession).status(), 400);
	await admin
		.getByRole("alert")
		.getByText(/invalid or has expired/i)
		.waitFor();
	assert.equal(new URL(admin.url()).hash, "");

	const byCode = member.waitForResponse(confirmURL);
	await member.getByLabel("Confirmation code").fill(change.code);
	await member.getByRole("button", { name: "Confirm email change" }).click();
	assert.equal((await byCode).status(), 204);
	await member
		.getByRole("status")
		.getByText(/Sign-in email updated/)
		.waitFor();
	await member.getByRole("button", { name: `Profile: ${newEmail}` }).waitFor();
	assert.equal(new URL(member.url()).pathname, "/account/settings");
	assert.deepEqual(await (await member.request.get("/v1/me")).json(), {
		user_id: memberId,
		email: newEmail,
	});
	// A second browser has an independent session, not just another tab.
	const otherDevice = await browser.newPage({ baseURL: origin });
	await signIn(otherDevice, adminEmail, "Sign in to Project desk");
	const newAdminEmail = `${crypto.randomUUID()}@example.test`;
	const adminChange = await requestEmailChange(admin, newAdminEmail);
	const { user_id: adminId } = await (await admin.request.get("/v1/me")).json();
	const linkTab = await adminContext.newPage();
	const byLink = linkTab.waitForResponse(confirmURL);
	await linkTab.goto(adminChange.url.href);
	assert.equal((await byLink).status(), 204);
	for (const tab of [linkTab, admin]) {
		await tab
			.getByRole("status")
			.getByText(/Sign-in email updated/)
			.waitFor();
		await tab
			.getByRole("button", { name: `Profile: ${newAdminEmail}` })
			.waitFor();
		assert.equal(tab.url(), `${origin}/account/settings`);
	}
	await linkTab.close();
	await otherDevice.goto("/account/settings");
	await otherDevice
		.getByRole("button", { name: `Profile: ${newAdminEmail}` })
		.waitFor();
	for (const device of [admin, otherDevice]) {
		assert.deepEqual(await (await device.request.get("/v1/me")).json(), {
			user_id: adminId,
			email: newAdminEmail,
		});
	}
	await admin.getByRole("button", { name: /^Revoke session:/ }).click();
	await admin
		.getByRole("dialog")
		.getByRole("button", { name: "Confirm revocation" })
		.click();
	await admin.getByText("Session revoked.", { exact: true }).waitFor();
	assert.equal((await otherDevice.request.get("/v1/me")).status(), 401);
	assert.equal((await admin.request.get("/v1/me")).status(), 200);
	await otherDevice.close();

	await member.goto("/account/settings");
	await confirm(member, "Delete account", "Permanently delete account");
	await member.getByLabel("Email address").waitFor();
	assert.equal((await member.request.get("/v1/me")).status(), 401);
	console.log(
		"PASS: direct invitation code sign-in, notification decline, project search, organization archive, restore and leave, email change by link and code, multi-device session retention, manual revocation, and account deletion",
	);
} finally {
	await browser.close();
}
