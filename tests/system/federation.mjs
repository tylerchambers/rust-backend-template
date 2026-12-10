import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { createRequire } from "node:module";
import { adminOrigin, origin, signInEmail } from "./mail.mjs";

const { chromium } = createRequire(
	new URL("../../sdk/package.json", import.meta.url),
)("playwright");
const issuer = process.env.FEDERATION_FIXTURE_ISSUER;
const north = "00000000-0000-7000-8000-000000000101";
const south = "00000000-0000-7000-8000-000000000102";
const workspace = (org) => `/v1/organizations/${org}/projects`;
const ownerMail = "owner@example.test";
const inviteeMail = `${randomUUID()}@example.test`;
const credentials = new Set();
let stage = "fixture configuration";
assert.equal(issuer, "https://127.0.0.1:58543");
assert.equal(origin, "http://localhost:58539");
assert.equal(adminOrigin, "http://admin.localhost:58539");
assert.equal(process.argv.slice(2).length, 2, "supply the Caddy and API logs");

async function pageFor(browser) {
	const context = await browser.newContext({ baseURL: origin });
	context.setDefaultTimeout(12000);
	// A misconfigured test must not send provider data to a live third party.
	await context.route("**/*", (route) => {
		const site = new URL(route.request().url()).origin;
		return [origin, adminOrigin, issuer].includes(site)
			? route.continue()
			: route.abort();
	});
	const page = await context.newPage();
	await page.goto("/");
	return page;
}

async function status(page, path, method = "GET", body, csrf = true) {
	return page.evaluate(
		async ({ path, method, body, csrf }) => {
			const headers = { "Content-Type": "application/json" };
			const token = document.cookie
				.split("; ")
				.find((c) => c.startsWith("__Host-csrf="));
			if (csrf && token)
				headers["x-csrf-token"] = token.slice("__Host-csrf=".length);
			return (
				await fetch(path, {
					method,
					headers,
					body: body === undefined ? undefined : JSON.stringify(body),
				})
			).status;
		},
		{ path, method, body, csrf },
	);
}

async function mailbox(page, address, subject) {
	await page.getByLabel("Email address").fill(address);
	await page.getByRole("button", { name: "Send sign-in email" }).click();
	const { code } = await signInEmail(address, subject);
	await page.getByLabel("Sign-in code").fill(code);
	await page.getByRole("button", { name: "Sign in", exact: true }).click();
}

async function approveProvider(page, subject, id, expectedStatus = 200) {
	const input = page.locator('input[name="username"]');
	await input.waitFor();
	const authorization = new URL(page.url());
	assert.equal(authorization.origin, issuer);
	const binding = (await page.context().cookies(origin)).find(
		(c) => c.name === "__Host-federation",
	);
	assert.ok(
		binding?.secure &&
			binding.httpOnly &&
			binding.sameSite === "Lax" &&
			binding.domain === "localhost",
	);
	assert.ok(
		!(await page.context().cookies(issuer)).some((c) =>
			c.name.startsWith("__Host-"),
		),
	);
	assert.equal(authorization.searchParams.get("code_challenge_method"), "S256");
	assert.equal(authorization.searchParams.get("response_type"), "code");
	const callback = `${origin}/v1/auth/federation/${id}/callback`;
	assert.equal(authorization.searchParams.get("redirect_uri"), callback);
	for (const key of ["state", "nonce", "code_challenge"]) {
		const value = authorization.searchParams.get(key);
		assert.ok(value && value.length >= 22, `missing ${key}`);
		credentials.add(value);
	}
	await input.fill(subject);
	const landing = page.waitForResponse(
		(r) => r.request().method() === "GET" && r.url().startsWith(`${callback}?`),
	);
	const completed = page.waitForResponse(
		(r) => r.request().method() === "POST" && r.url() === callback,
	);
	await page.locator('input[type="submit"]').click();
	const response = await landing;
	assert.equal(response.status(), 200);
	assert.match(await response.headerValue("cache-control"), /no-store/);
	assert.equal(await response.headerValue("referrer-policy"), "no-referrer");
	assert.ok(
		!(await response.headerValues("set-cookie")).some((c) =>
			c.startsWith("__Host-session="),
		),
	);
	const code = new URL(response.url()).searchParams.get("code");
	assert.ok(code);
	credentials.add(code);
	assert.equal((await completed).status(), expectedStatus);
	if (expectedStatus !== 200) {
		await page
			.getByText("Sign-in could not finish. Start a new attempt.")
			.waitFor();
		assert.ok(!new URL(page.url()).search);
		return;
	}
	await page.waitForFunction(
		(site) =>
			location.origin === site &&
			!location.pathname.endsWith("/callback") &&
			!new URLSearchParams(location.search).has("code") &&
			!new URLSearchParams(location.search).has("state"),
		origin,
	);
}

async function mailboxAction(page, label, address) {
	await page.getByRole("button", { name: label, exact: true }).click();
	const form = page.getByRole("region", { name: label, exact: true });
	await form
		.getByRole("button", { name: `Send verification email to ${address}` })
		.click();
	const { code } = await signInEmail(address, "Sign in to Project desk");
	await form.getByLabel("Sign-in code").fill(code);
	await form.getByRole("button", { name: "Verify and continue" }).click();
}

async function assertNoLinks(page, email) {
	const response = await page.request.get("/v1/account/sign-in-methods");
	assert.equal(response.status(), 200);
	const methods = await response.json();
	assert.ok(methods.email === email);
	assert.deepEqual(methods.linked, []);
}

const browser = await chromium.launch();
try {
	stage = "configured public catalog and start admission";
	const first = await pageFor(browser);
	const google = { name: "Continue with Google", exact: true };
	await first.getByRole("button", google).waitFor();
	await first
		.getByRole("button", { name: "Continue with GitHub", exact: true })
		.waitFor();
	assert.equal(
		await first.getByRole("button", { name: /North workforce/ }).count(),
		0,
	);
	assert.equal(
		await status(
			first,
			"/v1/auth/federation/google/start",
			"POST",
			{ purpose: "sign_in" },
			false,
		),
		403,
	);
	stage = "first-use OIDC callback and mailbox confirmation";
	await first.getByRole("button", google).click();
	await approveProvider(first, "public-owner", "google");
	await first.getByRole("heading", { name: "Verify your mailbox" }).waitFor();
	assert.equal(await status(first, "/v1/me"), 401);
	await mailbox(first, ownerMail, "Sign in to Project desk");
	await first
		.getByRole("heading", { name: "Review sign-in connection" })
		.waitFor();
	assert.deepEqual(
		(await (await first.request.get("/v1/account/sign-in-methods")).json())
			.linked,
		[],
	);
	await first.getByRole("button", { name: "Confirm connection" }).click();
	await first.getByText(/Connection confirmed/).waitFor();
	const original = await (await first.request.get("/v1/me")).json();
	assert.equal(original.email, ownerMail);
	assert.equal(await status(first, workspace(north)), 200);
	stage = "returning sign-in keeps local identity and workspace";
	const returning = await pageFor(browser);
	await returning.getByRole("button", google).click();
	await approveProvider(returning, "public-owner", "google");
	const again = await (await returning.request.get("/v1/me")).json();
	assert.equal(again.user_id, original.user_id);
	assert.equal(again.email, ownerMail);
	assert.equal(await status(returning, workspace(north)), 200);
	console.log(
		"PASS: public catalog, CSRF, OIDC first use, mailbox confirmation, returning identity",
	);

	stage = "consent denied: the attempt is spent before a code is exchanged";
	const denied = await pageFor(browser);
	await denied.getByRole("button", google).click();
	await denied.locator('input[name="username"]').waitFor();
	const originalRequest = denied.url();
	assert.equal(new URL(originalRequest).origin, issuer);
	const callback = `${origin}/v1/auth/federation/google/callback`;
	const rejected = denied.waitForResponse(
		(r) => r.url() === callback && r.request().method() === "POST",
	);
	// The stock IdP has a sign-in button but no Cancel button. Model only the
	// standard denial redirect from its page; no application response is mocked.
	await denied.evaluate((destination) => {
		const state = new URL(location.href).searchParams.get("state");
		const target = new URL(destination);
		target.searchParams.set("state", state);
		target.searchParams.set("error", "access_denied");
		location.assign(target.href);
	}, callback);
	assert.equal((await rejected).status(), 401);
	assert.equal(await status(denied, "/v1/me"), 401);
	// The provider can still return a valid code for this request. This must
	// fail specifically because the app already spent the denied attempt.
	await denied.goto(originalRequest);
	await approveProvider(denied, "public-owner", "google", 401);
	assert.equal(await status(denied, "/v1/me"), 401);
	await denied.goto("/");
	await denied.getByRole("button", google).click();
	await approveProvider(denied, "public-owner", "google");
	assert.equal(
		(await (await denied.request.get("/v1/me")).json()).user_id,
		original.user_id,
	);
	await denied.context().close();
	console.log(
		"PASS: consent denial spends state; a new start is required to sign in",
	);

	stage = "wrong browser: independent browser binding cannot complete sign-in";
	const initiating = await pageFor(browser);
	const other = await pageFor(browser);
	for (const tab of [initiating, other]) {
		await tab.getByRole("button", google).click();
		await tab.locator('input[name="username"]').waitFor();
	}
	// Finish the original provider prompt in the second context. Both have
	// valid browser bindings of their own; no session cookie or code is copied.
	await other.goto(initiating.url());
	await approveProvider(other, "public-owner", "google", 401);
	assert.equal(await status(other, "/v1/me"), 401);
	await approveProvider(initiating, "public-owner", "google");
	assert.equal(
		(await (await initiating.request.get("/v1/me")).json()).user_id,
		original.user_id,
	);
	await other.context().close();
	await initiating.context().close();
	console.log(
		"PASS: valid sign-in state cannot issue a session in another browser",
	);

	stage =
		"stale link: switching accounts before provider completion leaves both unlinked";
	const accountA = `${randomUUID()}@example.test`;
	const accountB = `${randomUUID()}@example.test`;
	const link = await pageFor(browser);
	await mailbox(link, accountA, "Welcome to Project desk");
	await link.getByRole("table", { name: "Active organizations" }).waitFor();
	await assertNoLinks(link, accountA);
	await link.goto("/account/settings");
	await mailboxAction(link, "Connect Google", accountA);
	await link.locator('input[name="username"]').waitFor();
	const signer = await pageFor(browser);
	await signer.getByLabel("Email address").fill(accountB);
	await signer.getByRole("button", { name: "Send sign-in email" }).click();
	const switchTab = await link.context().newPage();
	const invitationToSignIn = await signInEmail(
		accountB,
		"Welcome to Project desk",
	);
	await switchTab.goto(invitationToSignIn.url.href);
	await switchTab
		.getByRole("table", { name: "Active organizations" })
		.waitFor();
	await assertNoLinks(switchTab, accountB);
	await approveProvider(link, "unlinked-workflow-subject", "google", 403);
	await assertNoLinks(switchTab, accountB);
	// Read A's own settings independently, not via B's session or admin SQL.
	await signer.reload();
	await mailbox(signer, accountA, "Sign in to Project desk");
	await signer.getByRole("table", { name: "Active organizations" }).waitFor();
	await assertNoLinks(signer, accountA);
	await signer.context().close();
	await link.context().close();
	console.log(
		"PASS: switching local accounts during linking adds no method to either account",
	);

	stage = "new mailbox creates an account without membership";
	const newcomer = await pageFor(browser);
	await newcomer.getByRole("button", google).click();
	await approveProvider(newcomer, "new-customer", "google");
	const newMail = `${randomUUID()}@example.test`;
	await mailbox(newcomer, newMail, "Welcome to Project desk");
	await newcomer.getByRole("button", { name: "Confirm connection" }).click();
	await newcomer.getByText(/Connection confirmed/).waitFor();
	const newAccount = await (await newcomer.request.get("/v1/me")).json();
	assert.ok(newAccount.user_id && newAccount.user_id !== original.user_id);
	assert.equal(newAccount.email, newMail);
	assert.deepEqual(
		await (await newcomer.request.get("/v1/organizations")).json(),
		[],
	);
	await newcomer.context().close();

	stage = "existing email session before work policy change";
	const emailSession = await pageFor(browser);
	await mailbox(emailSession, ownerMail, "Sign in to Project desk");
	await emailSession
		.getByRole("table", { name: "Active organizations" })
		.waitFor();
	assert.equal(await status(emailSession, workspace(north)), 200);
	stage = "admin tests the work connection, then enables enforcement";
	await first.goto(`/organizations/${north}/settings`);
	await mailboxAction(first, "Test North workforce", ownerMail);
	await approveProvider(first, "work-owner", "example-north");
	await first.getByRole("button", { name: "Require North workforce" }).click();
	const requireDialog = first.getByRole("dialog", { name: "Require work SSO" });
	await requireDialog.getByRole("button", { name: "Require work SSO" }).click();
	await first.getByText("Required connection: North workforce").waitFor();
	assert.equal(await status(first, workspace(north)), 200);
	assert.equal(await status(returning, workspace(north)), 403);
	assert.equal(await status(emailSession, workspace(north)), 403);
	assert.equal(await status(returning, workspace(south)), 200);
	await emailSession.goto(`/organizations/${north}`);
	await emailSession
		.getByRole("button", { name: "Unlock with North workforce" })
		.waitFor();
	stage = "work-only session stays inside its organization";
	const work = await pageFor(browser);
	await work.goto(`/organizations/${north}/sso`);
	await work
		.getByRole("button", { name: "Sign in with work SSO: North workforce" })
		.click();
	await approveProvider(work, "work-owner", "example-north");
	assert.equal(await status(work, workspace(north)), 200);
	assert.equal(await status(work, workspace(south)), 403);
	assert.equal(
		await status(work, "/v1/organizations", "POST", { name: "Not allowed" }),
		403,
	);
	assert.equal(await status(work, "/v1/account/sign-in-methods"), 403);
	const portal = await work.context().newPage();
	await portal.goto(adminOrigin);
	assert.equal(await status(portal, "/v1/admin/me"), 401);
	console.log(
		"PASS: live SSO enforcement, organization-scoped session, independent operator authority",
	);

	stage = "invitee enrollment leaves invitation pending";
	const invitations = `/v1/organizations/${north}/invitations`;
	assert.equal(
		await status(first, invitations, "POST", {
			email: inviteeMail,
			is_admin: false,
		}),
		201,
	);
	const invited = await pageFor(browser);
	const { url } = await signInEmail(
		inviteeMail,
		"Welcome to Project desk — join Example North",
		"?next=invites",
	);
	await invited.goto(url.href);
	await invited.getByText(inviteeMail, { exact: true }).first().waitFor();
	const [invitation] = await (
		await invited.request.get("/v1/me/invitations")
	).json();
	const accept = `/v1/me/invitations/${invitation.id}/accept`;
	assert.equal(await status(invited, accept, "POST"), 403);
	await invited.getByRole("link", { name: "Set up work SSO" }).click();
	await mailboxAction(invited, "Enroll with North workforce", inviteeMail);
	await approveProvider(invited, "work-invitee", "example-north");
	assert.equal(await status(invited, workspace(north)), 403);
	await invited
		.getByRole("button", { name: "Accept invitation from Example North" })
		.click();
	const accepted = invited.waitForResponse(
		(r) => r.url() === origin + accept && r.request().method() === "POST",
	);
	await invited
		.getByRole("dialog", { name: "Accept invitation" })
		.getByRole("button", { name: "Accept invitation" })
		.click();
	assert.equal((await accepted).status(), 204);
	assert.equal(await status(invited, workspace(north)), 200);
	const member = await (await invited.request.get("/v1/me")).json();
	assert.equal(
		await status(
			first,
			`/v1/organizations/${north}/members/${member.user_id}/remove`,
			"POST",
		),
		204,
	);
	assert.equal(await status(invited, workspace(north)), 403);
	console.log(
		"PASS: invited member enrolls, explicitly accepts, and loses access on removal",
	);
	stage = "callback credential redaction";
	for (const path of process.argv.slice(2)) {
		const log = await Bun.file(path).text();
		assert.ok(log.length > 0, "missing service log evidence");
		for (const value of credentials)
			assert.ok(!log.includes(value), "callback material in service log");
	}
	console.log(
		"PASS: callback credentials absent from customer URL and service logs",
	);
} catch (error) {
	// Playwright's verbose navigation and assertion diagnostics can include a
	// callback URL or a login link. Report only a fixed stage and status codes.
	const statuses =
		typeof error.actual === "number" && typeof error.expected === "number"
			? ` (expected ${error.expected}, got ${error.actual})`
			: "";
	throw new Error(`Federation browser check failed: ${stage}${statuses}`);
} finally {
	await browser.close();
}
