import assert from "node:assert/strict";
import { createRequire } from "node:module";
import {
	adminOrigin,
	operatorSignInCode,
	origin,
	signInEmail,
} from "./mail.mjs";

const { chromium } = createRequire(
	new URL("../../sdk/package.json", import.meta.url),
)("playwright");
const browser = await chromium.launch();
let stage = "customer mailbox";
try {
	const context = await browser.newContext({ baseURL: origin });
	context.setDefaultTimeout(10000);
	const page = await context.newPage();
	await page.goto("/");
	await page.getByLabel("Email address").waitFor();
	assert.equal(
		await page.getByRole("button", { name: /Continue with/ }).count(),
		0,
	);
	const email = `${crypto.randomUUID()}@example.test`;
	await page.getByLabel("Email address").fill(email);
	await page.getByRole("button", { name: "Send sign-in email" }).click();
	const { code } = await signInEmail(email, "Welcome to Project desk");
	await page.getByLabel("Sign-in code").fill(code);
	await page.getByRole("button", { name: "Sign in", exact: true }).click();
	await page.getByRole("table", { name: "Active organizations" }).waitFor();
	assert.equal((await (await page.request.get("/v1/me")).json()).email, email);
	stage = "independent operator mailbox";
	const admin = await context.newPage();
	await admin.goto(adminOrigin);
	await admin
		.getByLabel("Operator email")
		.fill(process.env.TEST_OPERATOR_EMAIL);
	const opCode = await operatorSignInCode(process.env.TEST_OPERATOR_EMAIL, () =>
		admin.getByRole("button", { name: "Send sign-in code" }).click(),
	);
	await admin.getByLabel("Sign-in code").fill(opCode);
	await admin.getByRole("button", { name: "Sign in", exact: true }).click();
	await admin.getByRole("heading", { name: "Accounts", exact: true }).waitFor();
	assert.ok(
		!(await context.cookies(origin)).some((c) => c.name === "__Host-operator"),
	);
	assert.ok(
		!(await context.cookies(adminOrigin)).some(
			(c) => c.name === "__Host-session",
		),
	);
	assert.equal(
		await admin.evaluate(
			async () => (await fetch("/v1/auth/connections")).status,
		),
		404,
	);
	console.log(
		"PASS: email-only customer and independent operator mailbox sessions through Caddy",
	);
} catch {
	throw new Error(`Email-only regression failed: ${stage}`);
} finally {
	await browser.close();
}
