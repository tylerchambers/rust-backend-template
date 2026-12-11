import assert from "node:assert/strict";
import { once } from "node:events";
import { createRequire } from "node:module";
import { passCaptcha } from "./captcha.mjs";
import {
	adminOrigin,
	operatorSignInCode,
	origin,
	signInEmail,
} from "./mail.mjs";

const email = process.env.TEST_OPERATOR_EMAIL;
assert.ok(email, "A provisioned test operator is required");
const require = createRequire(
	new URL("../../sdk/package.json", import.meta.url),
);
const { chromium } = require("playwright");

async function signInOperator(page, address) {
	await page.getByLabel("Email address").fill(address);
	const code = await operatorSignInCode(address, () =>
		page.getByRole("button", { name: "Send sign-in code" }).click(),
	);
	const field = page.getByRole("textbox", { name: "Sign-in code" });
	await field.fill(code);
	await page.getByRole("button", { name: "Sign in", exact: true }).click();
	await page.locator("header").getByText(address, { exact: true }).waitFor();
}

async function switchOperators(context, admin) {
	const address = `${crypto.randomUUID()}@example.test`;
	await admin.getByRole("link", { name: "Operators", exact: true }).click();
	const provision = admin.getByRole("button", {
		name: "Provision operator",
		exact: true,
	});
	const dialog = admin.getByRole("dialog", { name: "Provision operator" });
	const submit = dialog.getByRole("button", { name: "Provision operator" });
	await provision.click();
	await dialog.getByLabel("Operator email").fill(address);
	await dialog.getByLabel("Reason").fill("Browser session handoff");
	await submit.click();
	await admin.getByText("Operator provisioned.", { exact: true }).waitFor();

	await provision.click();
	await dialog.getByLabel("Operator email").fill(address);
	await dialog.getByLabel("Reason").fill("Review existing operator access");
	const conflict = admin.waitForResponse(
		(response) =>
			response.request().method() === "POST" &&
			new URL(response.url()).pathname === "/v1/admin/operators",
	);
	await submit.click();
	assert.equal((await conflict).status(), 409);
	await dialog.getByText("Change not applied", { exact: true }).waitFor();
	await dialog.getByText(/This address already has operator access/).waitFor();
	await dialog.getByRole("button", { name: "Cancel" }).click();

	const peer = await context.newPage();
	await peer.goto(adminOrigin);
	await peer.locator("header").getByText(email, { exact: true }).waitFor();
	await admin.bringToFront();
	await provision.click();
	const draftEmail = `${crypto.randomUUID()}@example.test`;
	const draftReason = "Draft for the original operator";
	await dialog.getByLabel("Operator email").fill(draftEmail);
	await dialog.getByLabel("Reason").fill(draftReason);

	const me = "**/v1/admin/me";
	const checking = admin.getByText("Checking your session…", {
		exact: true,
	});
	const sameOperator = Promise.withResolvers();
	await admin.route(
		me,
		async (route) => {
			await sameOperator.promise;
			await route.continue();
		},
		{ times: 1 },
	);
	try {
		// Headless pages stay visible. Deliver the browser's visibility notification
		// explicitly, but let the actual identity endpoint answer it.
		await admin.evaluate(() =>
			document.dispatchEvent(new Event("visibilitychange")),
		);
		await checking.waitFor();
		await dialog.waitFor({ state: "hidden" });
		await admin
			.locator("header")
			.getByText(email, { exact: true })
			.waitFor({ state: "hidden" });
	} finally {
		sameOperator.resolve();
	}
	await dialog.waitFor();
	assert.equal(await dialog.getByLabel("Reason").inputValue(), draftReason);
	assert.equal(
		await dialog.getByLabel("Operator email").inputValue(),
		draftEmail,
	);

	// Hold responses in Chromium. The sign-in broadcast cancels the older
	// signed-out query; disabling interception releases only live requests.
	const transport = await context.newCDPSession(admin);
	await transport.send("Fetch.enable", {
		patterns: [
			{ urlPattern: `${adminOrigin}/v1/admin/me`, requestStage: "Response" },
		],
	});
	const nextIdentity = () =>
		once(transport, "Fetch.requestPaused", {
			signal: AbortSignal.timeout(15000),
		});
	try {
		const signedOutCheck = nextIdentity();
		await peer.getByRole("button", { name: "Sign out" }).click();
		assert.equal((await signedOutCheck)[0].responseStatusCode, 401);
		await peer.getByLabel("Email address").waitFor();
		assert.equal(
			await peer.evaluate(async () => (await fetch("/v1/admin/me")).status),
			401,
		);
		await checking.waitFor();
		await dialog.waitFor({ state: "hidden" });
		await admin.getByRole("navigation").waitFor({ state: "hidden" });

		const signedInCheck = nextIdentity();
		await signInOperator(peer, address);
		assert.equal((await signedInCheck)[0].responseStatusCode, 200);
		assert.equal(await checking.isVisible(), true);
		assert.equal(await dialog.isVisible(), false);
	} finally {
		await transport.send("Fetch.disable");
		await transport.detach();
	}
	await admin.locator("header").getByText(address, { exact: true }).waitFor();
	assert.equal(await dialog.isVisible(), false);
	await provision.click();
	assert.equal(await dialog.getByLabel("Operator email").inputValue(), "");
	assert.equal(await dialog.getByLabel("Reason").inputValue(), "");
	await dialog.getByRole("button", { name: "Cancel" }).click();

	// Retire only this fixture grant; the bootstrap operator stays active.
	await admin.getByLabel("Search operators").fill(address);
	await admin
		.getByRole("table", { name: "Operators" })
		.getByRole("link", { name: address })
		.click();
	await admin.getByRole("button", { name: "Revoke operator" }).click();
	const revoke = admin.getByRole("dialog", { name: "Revoke operator" });
	await revoke.getByLabel("Reason").fill("Browser session handoff finished");
	await revoke.getByRole("button", { name: "Revoke operator" }).click();
	await admin.getByLabel("Email address").waitFor();
	await peer.close();
}

const browser = await chromium.launch();
try {
	const context = await browser.newContext({ baseURL: origin });
	context.setDefaultTimeout(15000);
	const customer = await context.newPage();
	const admin = await context.newPage();
	await customer.goto("/");
	const customerEmail = `${crypto.randomUUID()}@example.test`;
	await customer.getByLabel("Email address").fill(customerEmail);
	await passCaptcha(customer);
	await customer.getByRole("button", { name: "Send sign-in email" }).click();
	const { url } = await signInEmail(customerEmail, "Welcome to Project desk");
	await customer.goto(url.href);
	await customer.getByRole("table", { name: "Active organizations" }).waitFor();
	const name = `Portal browser ${crypto.randomUUID()}`;
	await customer.getByRole("link", { name: "New organization" }).click();
	await customer.getByLabel("Organization name").fill(name);
	await customer.getByRole("button", { name: "Create organization" }).click();
	await customer.getByRole("link", { name, exact: true }).waitFor();

	await admin.goto(adminOrigin);
	await signInOperator(admin, email);
	await admin.getByRole("heading", { name: "Accounts", exact: true }).waitFor();
	assert.equal(new URL(admin.url()).origin, adminOrigin);
	for (const [site, session, other] of [
		[origin, "__Host-session", "__Host-operator"],
		[adminOrigin, "__Host-operator", "__Host-session"],
	]) {
		const cookies = await context.cookies(site);
		for (const name of [session, "__Host-csrf"]) {
			const cookie = cookies.find((cookie) => cookie.name === name);
			assert.ok(cookie, `Missing ${name} on ${site}`);
			assert.equal(cookie.domain, new URL(site).hostname);
			assert.equal(cookie.secure, true);
		}
		assert.ok(
			!cookies.some((cookie) => cookie.name === other),
			`${other} reached ${site}`,
		);
	}
	await admin.getByLabel("Search accounts").fill(customerEmail);
	await admin
		.getByRole("table", { name: "Accounts" })
		.getByRole("link", { name: customerEmail })
		.click();
	await admin.getByRole("link", { name, exact: true }).click();
	await admin
		.getByRole("table", { name: "Members", exact: true })
		.getByRole("link", { name: customerEmail })
		.waitFor();
	const reason = `Reviewed by operator ${crypto.randomUUID()}`;
	// Withhold the actual response after the server has handled the browser's POST.
	const transport = await context.newCDPSession(admin);
	await transport.send("Fetch.enable", {
		patterns: [
			{
				urlPattern: `${adminOrigin}/v1/admin/organizations/*/archive`,
				requestStage: "Response",
			},
		],
	});
	await admin.getByRole("button", { name: "Archive organization" }).click();
	const archive = admin.getByRole("dialog", { name: "Archive organization" });
	await archive.getByLabel("Reason").fill(reason);
	const [[{ requestId, responseStatusCode }]] = await Promise.all([
		once(transport, "Fetch.requestPaused", {
			signal: AbortSignal.timeout(15000),
		}),
		archive.getByRole("button", { name: "Archive organization" }).click(),
	]);
	assert.equal(responseStatusCode, 204);
	await transport.send("Fetch.failRequest", {
		requestId,
		errorReason: "ConnectionReset",
	});
	await transport.detach();
	const review = admin.getByRole("dialog", { name: "Review current state" });
	await review.getByText("Change outcome unknown", { exact: true }).waitFor();
	await review.getByText(/check the audit log before trying again/).waitFor();
	assert.equal(
		await review.getByRole("button", { name: "Archive organization" }).count(),
		0,
	);
	await review.getByRole("button", { name: "Review current state" }).click();

	await admin.getByRole("button", { name: "Restore organization" }).click();
	const restore = admin.getByRole("dialog", { name: "Restore organization" });
	await restore.getByLabel("Reason").fill(reason);
	await restore.getByRole("button", { name: "Restore organization" }).click();
	await restore.waitFor({ state: "hidden" });
	await admin.getByRole("link", { name: "Audit log", exact: true }).click();
	const filtered = admin.waitForResponse((response) => {
		const { pathname, searchParams } = new URL(response.url());
		return (
			pathname === "/v1/admin/audit-log" && searchParams.get("q") === reason
		);
	});
	await admin.getByLabel("Search audit log").fill(reason);
	const events = admin.getByRole("table", { name: "Audit log" });
	assert.equal((await filtered).status(), 200);
	const changes = events.getByRole("row").filter({ hasText: reason });
	await changes.getByText("organization.archived", { exact: true }).waitFor();
	await changes.getByText("organization.restored", { exact: true }).waitFor();
	assert.equal(await changes.count(), 2);
	await switchOperators(context, admin);
	await customer.reload();
	await customer.getByRole("link", { name, exact: true }).waitFor();
	assert.equal((await customer.request.get("/v1/me")).status(), 200);
} finally {
	await browser.close();
}
