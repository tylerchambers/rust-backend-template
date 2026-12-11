import { test } from "bun:test";
import assert from "node:assert/strict";
import { SQL } from "bun";
import { captchaHeaders } from "./captcha.mjs";
import { edgeFetch } from "./edge-fetch.mjs";
import {
	adminOrigin,
	operatorSignInCode,
	origin,
	signInEmail,
} from "./mail.mjs";

// Each client has an independent cookie jar. Failures identify the route, never its credentials.
class Client {
	cookies = new Map();

	constructor(origin) {
		this.origin = origin;
	}

	async request(
		path,
		expected,
		body,
		method = body === undefined ? "GET" : "POST",
	) {
		const response = await edgeFetch(new URL(path, this.origin), {
			method,
			headers: {
				Origin: this.origin,
				Cookie: Array.from(this.cookies, ([k, v]) => `${k}=${v}`).join("; "),
				"x-csrf-token": this.cookies.get("__Host-csrf") ?? "",
				"content-type": "application/json",
				...(method === "POST" ? captchaHeaders(path) : {}),
			},
			body: body === undefined ? undefined : JSON.stringify(body),
		});
		assert.equal(response.status, expected, `${method} ${path.split("?")[0]}`);
		for (const cookie of response.headers.getSetCookie()) {
			const [key, value] = cookie.split(";", 1)[0].split("=");
			this.cookies.set(key, value);
		}
		return response;
	}

	async json(path, body, expected = 200) {
		return (await this.request(path, expected, body)).json();
	}
}

async function customer(
	email = `${crypto.randomUUID()}@example.test`,
	subject = "Welcome to Project desk",
) {
	const client = new Client(origin);
	await client.request("/v1/auth/csrf", 204);
	await client.request("/v1/auth/request", 202, { email });
	const { code } = await signInEmail(email, subject);
	const { user_id: id } = await client.json("/v1/auth/confirm", {
		email,
		code,
	});
	return { client, email, id };
}

async function operator(email, { checkReplay = true } = {}) {
	const client = new Client(adminOrigin);
	await client.request("/v1/admin/auth/csrf", 204);
	const code = await operatorSignInCode(email, () =>
		client.request("/v1/admin/auth/request", 202, { email }),
	);
	await client.request("/v1/admin/auth/confirm", 204, { email, code });
	if (checkReplay) {
		await client.request("/v1/admin/auth/confirm", 401, { email, code });
	}
	return client;
}

test("operator authority is independent, tenant writes preserve invariants, and only committed changes appear in the audit log", async () => {
	const email = process.env.TEST_OPERATOR_EMAIL;
	assert.ok(
		email && process.env.TEST_DATABASE_URL && process.env.DATABASE_URL,
		"Requires a bootstrapped disposable installation",
	);
	const admin = await operator(email);
	const me = await admin.json("/v1/admin/me");
	const ops = "/v1/admin/operators";
	const reason = `Review ${crypto.randomUUID()}`;
	await admin.request("/v1/me", 404);
	const directory = await admin.json(ops);
	assert.ok(
		directory.length < 50 && directory.filter((op) => !op.revoked).length === 1,
		"Final-operator test requires a disposable, single-operator installation",
	);
	await admin.request(`${ops}/${me.id}/revoke`, 409, { reason });

	const secondaryEmail = `${crypto.randomUUID()}@example.test`;
	await admin.request(ops, 204, { email: secondaryEmail, reason });
	const second = await operator(secondaryEmail);
	const secondary = await second.json("/v1/admin/me");
	assert.equal(secondary.email, secondaryEmail);
	await admin.request(`${ops}/${secondary.id}/revoke`, 204, { reason });
	await second.request("/v1/admin/accounts", 401);
	await second.request(ops, 401, { email: secondaryEmail, reason });
	assert.equal((await admin.json(`${ops}/${secondary.id}`)).revoked, true);

	const alice = await customer();
	const bob = await customer();
	const orgA = await alice.client.json(
		"/v1/organizations",
		{ name: `A ${reason}` },
		201,
	);
	const orgB = await bob.client.json(
		"/v1/organizations",
		{ name: `B ${reason}` },
		201,
	);
	const baseB = `/v1/organizations/${orgB.id}`;
	await alice.client.request(baseB, 403);
	assert.deepEqual(
		(await admin.json(`/v1/admin/organizations?q=${orgB.id}`)).map((o) => o.id),
		[orgB.id],
	);
	const anon = new Client(adminOrigin);
	await anon.request("/v1/admin/auth/csrf", 204);
	const customerOnPortal = new Client(adminOrigin);
	customerOnPortal.cookies.set(
		"__Host-session",
		alice.client.cookies.get("__Host-session"),
	);
	await customerOnPortal.request("/v1/admin/auth/csrf", 204);
	for (const resource of [
		"accounts",
		"organizations",
		"projects",
		"invitations",
		"audit-log",
		"operators",
		"me",
	]) {
		await anon.request(`/v1/admin/${resource}`, 401);
		await alice.client.request(`/v1/admin/${resource}`, 404);
		await customerOnPortal.request(`/v1/admin/${resource}`, 401);
	}
	// Relabeling a valid customer bearer does not turn it into an operator credential.
	anon.cookies.set(
		"__Host-operator",
		alice.client.cookies.get("__Host-session"),
	);
	await anon.request("/v1/admin/accounts?q=no-matches", 401);
	await customerOnPortal.request(ops, 401, { email: alice.email, reason });
	await customerOnPortal.request("/v1/admin/auth/request", 202, {
		email: alice.email,
	});
	assert.deepEqual(await admin.json(`${ops}?q=${alice.email}`), []);

	const fixtures = new SQL(process.env.TEST_DATABASE_URL);
	const runtime = new SQL(process.env.DATABASE_URL);
	try {
		const projects =
			await fixtures`INSERT INTO projects(id, organization_id, name) SELECT uuidv7(), ${orgB.id}::uuid, ${reason} || ' ' || n FROM generate_series(1,51) n RETURNING id`;
		const ids = projects.map((p) => p.id).sort();
		const collection = `/v1/admin/projects?organization=${orgB.id}&q=${encodeURIComponent(reason)}`;
		const first = await admin.json(collection);
		assert.deepEqual(
			first.map((p) => p.id),
			ids.slice(0, 50),
		);
		assert.deepEqual(
			(await admin.json(`${collection}&after=${first.at(-1).id}`)).map(
				(p) => p.id,
			),
			ids.slice(50),
		);
		const id = ids[0];
		const project = `/v1/admin/projects/${id}`;
		const account = `/v1/admin/accounts/${alice.id}`;
		assert.equal((await admin.json(project)).organization_name, `B ${reason}`);
		assert.deepEqual(Object.keys(await admin.json(account)).sort(), [
			"disabled",
			"email",
			"id",
			"verified_at",
		]);
		assert.equal(
			(await admin.json(`${account}/memberships`))[0].organization_id,
			orgA.id,
		);
		assert.equal(
			(await admin.json(`/v1/admin/organizations/${orgA.id}/members`))[0]
				.account_id,
			alice.id,
		);
		await customerOnPortal.request(`${project}/archive`, 401, {
			reason,
			version: 1,
		});
		await admin.request(`${project}/archive`, 400, { reason: " ", version: 1 });
		await admin.request(`${account}/suspend`, 409, { reason }); // only active tenant admin
		assert.deepEqual(await alice.client.json("/v1/me"), {
			user_id: alice.id,
			email: alice.email,
		});
		await fixtures`INSERT INTO memberships(organization_id,user_id,is_admin) VALUES(${orgA.id},${bob.id},true)`;
		await admin.request(`${account}/suspend`, 204, { reason });
		await alice.client.request("/v1/me", 401);
		assert.equal((await admin.json(account)).disabled, true);
		await admin.request(`${account}/restore`, 204, { reason });
		await alice.client.request("/v1/me", 401); // restoration never resurrects sessions
		assert.equal((await admin.json(account)).disabled, false);

		const org = `/v1/admin/organizations/${orgB.id}`;
		await admin.request(`${org}/archive`, 204, { reason });
		assert.equal((await admin.json(org)).archived, true);
		await admin.request(`${project}/archive`, 409, { reason, version: 1 });
		await admin.request(`${org}/restore`, 204, { reason });
		// Exercise the failure after the project write, rather than failing input
		// validation before it. Only this sentinel note is rejected in the disposable DB.
		await fixtures`ALTER TABLE operator_audit_events ADD CONSTRAINT integration_reject_note CHECK (reason <> 'Integration audit storage rejection') NOT VALID`;
		try {
			await admin.request(`${project}/archive`, 503, {
				reason: "Integration audit storage rejection",
				version: 1,
			});
			const unchanged = await admin.json(project);
			assert.equal(unchanged.version, 1);
			assert.equal(unchanged.archived, false);
		} finally {
			await fixtures`ALTER TABLE operator_audit_events DROP CONSTRAINT integration_reject_note`;
		}
		const changed = await admin.request(`${project}/archive`, 204, {
			reason,
			version: 1,
		});
		assert.equal(
			(await bob.client.json(`${baseB}/projects/${id}`)).archived,
			true,
		);
		await admin.request(`${project}/restore`, 409, { reason, version: 1 });
		await admin.request(`${project}/restore`, 204, { reason, version: 2 });
		assert.equal((await admin.json(project)).archived, false);
		const invitation = await bob.client.json(
			`${baseB}/invitations`,
			{ email: alice.email, is_admin: false },
			201,
		);
		const invitationPath = `/v1/admin/invitations/${invitation.id}`;
		assert.equal((await admin.json(invitationPath)).status, "pending");
		await admin.request(`${invitationPath}/revoke`, 204, { reason });
		assert.equal(
			(await bob.client.json(`${baseB}/invitations`))[0].status,
			"revoked",
		);

		const audit = `/v1/admin/audit-log?q=${encodeURIComponent(reason)}&actor=${me.id}`;
		const events = await admin.json(audit);
		assert.equal(events.length, 9); // two operator, two account, two org, two project, one invite
		const [event] = await admin.json(
			`${audit}&resource_type=project&action=project.archived&from=2000-01-01T00:00:00Z&until=2100-01-01T00:00:00Z`,
		);
		assert.equal(event.target_id, id);
		assert.equal(event.organization_id, orgB.id);
		assert.equal(event.operator_id, me.id);
		assert.equal(event.correlation_id, changed.headers.get("x-request-id"));
		assert.equal(event.reason, reason);
		assert.equal(event.reviewed_version, 1);
		assert.deepEqual(
			await admin.json(`${audit}&after=${events[0].id}`),
			events.slice(1),
		);
		assert.deepEqual(
			await admin.json(`${audit}&until=2000-01-01T00:00:00Z`),
			[],
		);
		const unscoped =
			await runtime`SELECT id FROM organizations WHERE id IN (${orgA.id},${orgB.id})`;
		assert.equal(unscoped.length, 0);
		const [privileges] =
			await runtime`SELECT has_table_privilege(current_user, 'operator_audit_events', 'UPDATE') AS editable, has_table_privilege(current_user, 'operator_audit_events', 'DELETE') AS removable, pg_has_role(current_user,'platform_projection_reader','MEMBER') AS reader, has_function_privilege(current_user,'public.issue_operator_code(text,bytea)','EXECUTE') AS issue, has_function_privilege(current_user,'public.consume_operator_code(text,bytea,bytea)','EXECUTE') AS mint`;
		assert.deepEqual(privileges, {
			editable: false,
			removable: false,
			reader: false,
			issue: false,
			mint: false,
		});
		await assert.rejects(
			runtime`SELECT * FROM public.platform_read_accounts(NULL, NULL, NULL, '')`,
		);
	} finally {
		await fixtures.close();
		await runtime.close();
	}
}, 30000);

test("restoring a break-glass-disabled customer allows a fresh email change without reviving the old session", async () => {
	const operatorEmail = process.env.TEST_OPERATOR_EMAIL;
	assert.ok(
		operatorEmail && process.env.TEST_DATABASE_URL,
		"Requires a bootstrapped disposable installation",
	);
	const admin = await operator(operatorEmail, { checkReplay: false });
	const target = await customer();
	const proposed = `${crypto.randomUUID()}@example.test`;
	await target.client.request("/v1/me/email/request", 202, { email: proposed });

	const fixtures = new SQL(process.env.TEST_DATABASE_URL);
	try {
		// The incident procedure locks the identity before revoking sessions. It
		// does not touch email-change proofs or need grants on that table.
		await fixtures.begin(async (tx) => {
			await tx`UPDATE users SET disabled=true WHERE id=${target.id}`;
			await tx`UPDATE sessions SET revoked_at=clock_timestamp() WHERE user_id=${target.id} AND revoked_at IS NULL`;
		});
		const [state] = await fixtures`
			SELECT EXISTS (
				SELECT FROM email_change_proofs p JOIN sessions s ON s.id=p.session_id
				WHERE p.user_id=${target.id} AND p.expires_at>clock_timestamp() AND s.revoked_at IS NOT NULL
			) AS stranded`;
		assert.equal(state.stranded, true);
	} finally {
		await fixtures.close();
	}

	await admin.request(`/v1/admin/accounts/${target.id}/restore`, 204, {
		reason: "Incident resolved in isolated fixture",
	});
	await target.client.request("/v1/me", 401);
	const fresh = await customer(target.email, "Sign in to Project desk");
	assert.equal(fresh.id, target.id);
	await fresh.client.request("/v1/me/email/request", 202, { email: proposed });
	const { pending } = await fresh.client.json("/v1/me/email");
	assert.equal(pending.email, proposed);
	assert.equal(pending.requested_in_this_session, true);
}, 30000);
