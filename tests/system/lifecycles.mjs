import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { emailedSignInUrl, mailText, origin } from "./mail.mjs";

const require = createRequire(
	new URL("../../sdk/package.json", import.meta.url),
);
const { chromium } = require("playwright");

async function signIn(page, email) {
	await page.goto("/");
	await page.getByLabel("Email address").fill(email);
	await page.getByRole("button", { name: "Send sign-in link" }).click();
	await page.goto((await emailedSignInUrl(email)).href);
	await page
		.getByRole("button", { name: "Confirm sign in", exact: true })
		.click();
	await page.getByRole("button", { name: `Profile: ${email}` }).waitFor();
}

async function post(page, path, data, status) {
	const csrf = (await page.context().cookies()).find(
		(cookie) => cookie.name === "__Host-csrf",
	);
	assert.ok(csrf);
	const response = await page.request.post(path, {
		headers: { Origin: origin, "x-csrf-token": csrf.value },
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
	const admin = await browser.newPage({ baseURL: origin });
	const member = await browser.newPage({ baseURL: origin });
	const memberEmail = `${crypto.randomUUID()}@example.test`;
	await signIn(admin, `${crypto.randomUUID()}@example.test`);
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
		const message = await mailText(memberEmail, "Organization invitation");
		const hash = message.match(/\/accept-invitation#([^\s]+)/)?.[1];
		assert.ok(hash?.startsWith(`${org}:${id}:`));
		return {
			path: `${base}/invitations/${id}/accept`,
			token: hash.split(":").at(-1),
		};
	}

	// The recipient has no tenant access. Decline from Account settings also retires the emailed link.
	const first = await invitation();
	await member.goto("/#/account/settings");
	await confirm(
		member,
		"Decline invitation from Lifecycle workspace",
		"Decline invitation",
	);
	await member.getByText("No pending invitations.").waitFor();
	await post(member, first.path, { token: first.token }, 403);
	const next = await invitation();
	await post(member, next.path, { token: next.token }, 204);

	await member.goto(`/#/organizations/${org}`);
	await member.getByLabel("Project name starts with").fill("INDEX NE");
	const search = member.waitForResponse(
		(response) =>
			new URL(response.url()).pathname === projects &&
			new URL(response.url()).searchParams.has("q"),
	);
	await member.getByRole("button", { name: "Search", exact: true }).click();
	const matches = await (await search).json();
	assert.deepEqual(
		matches.map((row) => row.id),
		[project],
	);
	await member.getByRole("link", { name: "Index Needle", exact: true }).click();
	assert.equal(
		await member.getByRole("button", { name: "Delete project" }).count(),
		0,
	);
	const detail = `${projects}/${project}`;
	await admin.goto(`/#/organizations/${org}/projects/${project}`);
	let renameRequests = 0;
	admin.on("request", (request) => {
		const path = new URL(request.url()).pathname;
		if (request.method() === "PATCH" && path === detail) renameRequests++;
	});
	for (const conflictOn of ["refetch", "submit"]) {
		const requestsBefore = renameRequests;
		await admin.getByRole("button", { name: "Rename project" }).click();
		const draft = admin.getByLabel("New project name");
		await draft.fill("Unpublished name");
		await confirm(member, "Archive project");
		await member.getByRole("button", { name: "Restore project" }).waitFor();
		assert.equal(
			await member.getByRole("button", { name: "Rename project" }).count(),
			0,
		);

		const save = admin.getByRole("button", { name: "Save name" });
		if (conflictOn === "refetch") {
			await admin.evaluate(() => window.dispatchEvent(new Event("focus")));
		} else {
			const rejected = admin.waitForResponse(
				(response) =>
					response.request().method() === "PATCH" &&
					new URL(response.url()).pathname === detail,
			);
			await save.click();
			assert.equal((await rejected).status(), 409);
		}
		await admin
			.getByRole("alert")
			.getByText(/This project was archived/)
			.waitFor();
		assert.equal(await draft.inputValue(), "Unpublished name");
		assert.equal(await save.isDisabled(), true);
		assert.equal(
			await admin
				.getByRole("button", { name: "Continue with this version" })
				.count(),
			0,
		);
		await admin.getByRole("button", { name: "Cancel", exact: true }).click();
		await admin
			.getByRole("heading", { name: "Index Needle", exact: true })
			.waitFor();
		await admin.getByRole("button", { name: "Restore project" }).waitFor();
		assert.equal(
			renameRequests - requestsBefore,
			conflictOn === "submit" ? 1 : 0,
		);

		await confirm(member, "Restore project");
		await member.getByRole("button", { name: "Rename project" }).waitFor();
		await admin.reload();
	}
	await confirm(admin, "Delete project");
	await admin.waitForURL(`${origin}/#/organizations/${org}`);
	assert.equal(
		(await member.request.get(`${projects}/${project}`)).status(),
		404,
	);

	await admin.goto(`/#/organizations/${org}/settings`);
	await admin.getByLabel("Organization name").fill("Renamed workspace");
	await confirm(admin, "Rename organization");
	await admin
		.getByRole("heading", { name: "Renamed workspace settings" })
		.waitFor();
	await member.goto(`/#/organizations/${org}/settings`);
	await confirm(member, "Leave organization");
	await member.waitForURL(`${origin}/#/`);
	assert.equal((await member.request.get(base)).status(), 403);
	await confirm(admin, "Delete organization");
	await admin.waitForURL(`${origin}/#/`);
	assert.deepEqual(
		await (await admin.request.get("/v1/organizations")).json(),
		[],
	);

	await member.goto("/#/account/settings");
	const newEmail = `${crypto.randomUUID()}@example.test`;
	await member.getByLabel("New sign-in email").fill(newEmail);
	await member.getByRole("button", { name: "Send confirmation code" }).click();
	const proof = (
		await mailText(newEmail, "Confirm your new sign-in email")
	).match(/^[a-f0-9]{64}\r?$/m)?.[0];
	assert.ok(proof);
	await member.getByLabel("Confirmation code").fill(proof.trim());
	await member.getByRole("button", { name: "Confirm email change" }).click();
	await member.getByLabel("Email address").waitFor();
	await signIn(member, newEmail);
	assert.deepEqual(await (await member.request.get("/v1/me")).json(), {
		user_id: memberId,
		email: newEmail,
	});
	await member.goto("/#/account/settings");
	await confirm(member, "Delete account", "Permanently delete account");
	await member.getByLabel("Email address").waitFor();
	assert.equal((await member.request.get("/v1/me")).status(), 401);
	console.log(
		"PASS: project search and lifecycle, organization rename/leave/delete, recipient decline, verified email change and account deletion",
	);
} finally {
	await browser.close();
}
