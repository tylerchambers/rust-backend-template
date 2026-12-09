import { test } from "bun:test";
import assert from "node:assert/strict";
import { SQL } from "bun";

async function readAcrossAuthorizationWait(
	db,
	reader,
	operator,
	bearer,
	invite,
) {
	const [{ pid }] = await reader`SELECT pg_backend_pid() AS pid`;
	// Start the deadline inside the read statement: even a delayed test runner
	// cannot accidentally start a read of an already-expired fixture.
	await reader`CREATE FUNCTION pg_temp.read_at_expiry(token text, target uuid, deadline timestamptz)
		RETURNS boolean LANGUAGE plpgsql AS $$
		BEGIN
			UPDATE public.invitations SET expires_at = deadline WHERE id = target;
			RETURN (SELECT i.expired FROM public.platform_read_invitations(token, target, NULL, NULL, '') i);
		END $$`;
	const lifetime = "500 milliseconds";
	const locked = Promise.withResolvers();
	const [rows] = await Promise.all([
		locked.promise.then(
			() => reader`SELECT pg_temp.read_at_expiry(
			${bearer}, ${invite}, statement_timestamp() + ${lifetime}::interval) AS expired`,
		),
		db.begin(async (gate) => {
			// Compatible with the fixture session's FK lock, but not authorization's FOR SHARE.
			await gate`SELECT id FROM public.platform_operators WHERE id = ${operator} FOR NO KEY UPDATE`;
			locked.resolve();
			const timeout = performance.now() + 5000;
			while (true) {
				const [{ waiting }] =
					await gate`SELECT pg_backend_pid() = ANY(pg_blocking_pids(${pid})) AS waiting`;
				if (waiting) break;
				assert.ok(
					performance.now() < timeout,
					"Reader did not reach the authorization lock",
				);
				await Bun.sleep(10);
			}
			await gate`SELECT pg_sleep_until(query_start + ${lifetime}::interval)
				FROM pg_stat_activity WHERE pid = ${pid}`;
		}),
	]);
	assert.equal(
		rows[0].expired,
		true,
		"Read returned the pre-authorization invitation state",
	);
}

test("catalog reads respect the parent archive state, related-row search, and post-authorization expiry", async () => {
	const { TEST_DATABASE_URL, TEST_OPERATOR_EMAIL } = process.env;
	assert.ok(
		TEST_DATABASE_URL && TEST_OPERATOR_EMAIL,
		"Requires a bootstrapped disposable installation",
	);
	const db = new SQL(TEST_DATABASE_URL);
	try {
		const reader = await db.reserve();
		try {
			await reader`BEGIN`;
			await reader`SET LOCAL statement_timeout = '8s'`;
			const [operator] =
				await reader`SELECT id FROM public.platform_operators WHERE email = ${TEST_OPERATOR_EMAIL} AND revoked_at IS NULL`;
			assert.ok(operator, "Missing disposable test operator");
			// Only this connection sees the synthetic session and the catalog rows.
			const bearer = crypto.randomUUID();
			await reader`INSERT INTO public.operator_sessions(operator_id, token_hash)
				VALUES (${operator.id}, sha256(convert_to(${bearer}, 'UTF8')))`;

			const org = crypto.randomUUID();
			const otherOrg = crypto.randomUUID();
			const account = crypto.randomUUID();
			const otherAccount = crypto.randomUUID();
			const project = crypto.randomUUID();
			const invite = crypto.randomUUID();
			await reader`INSERT INTO public.organizations (id, name, archived)
				VALUES (${org}, 'Acme', true), (${otherOrg}, 'Northwind', false)`;
			await reader`INSERT INTO public.users (id, email)
				VALUES (${account}, ${`${account}@acme.test`}), (${otherAccount}, ${`${otherAccount}@example.test`})`;
			await reader`INSERT INTO public.memberships (organization_id, user_id, is_admin)
				VALUES (${org}, ${account}, true), (${otherOrg}, ${account}, true), (${org}, ${otherAccount}, false)`;
			await reader`INSERT INTO public.projects (id, organization_id, name) VALUES (${project}, ${org}, 'Export')`;
			await reader`INSERT INTO public.invitations (id, organization_id, invited_by_user_id, email, is_admin, expires_at)
				VALUES (${invite}, ${org}, ${account}, 'recipient@example.test', false, clock_timestamp() + interval '1 day')`;

			await readAcrossAuthorizationWait(
				db,
				reader,
				operator.id,
				bearer,
				invite,
			);
			await reader`SET LOCAL ROLE template_app`;
			const [child] =
				await reader`SELECT archived, organization_archived FROM public.platform_read_projects(${bearer}, ${project}, NULL, NULL, '')`;
			assert.deepEqual(child, { archived: false, organization_archived: true });
			const [offer] =
				await reader`SELECT organization_archived, accepted, revoked, declined, expired FROM public.platform_read_invitations(${bearer}, ${invite}, NULL, NULL, '')`;
			assert.deepEqual(offer, {
				organization_archived: true,
				accepted: false,
				revoked: false,
				declined: false,
				expired: true,
			});

			// Both fixed parents match 'Acme'; only one sibling matches in each direction.
			for (const term of ["aCmE", org]) {
				const rows =
					await reader`SELECT organization_id FROM public.platform_read_account_memberships(${bearer}, ${account}, NULL, ${term})`;
				assert.deepEqual(
					rows.map((row) => row.organization_id),
					[org],
				);
			}
			for (const term of ["aCmE", account]) {
				const rows =
					await reader`SELECT account_id FROM public.platform_read_organization_members(${bearer}, ${org}, NULL, ${term})`;
				assert.deepEqual(
					rows.map((row) => row.account_id),
					[account],
				);
			}
		} finally {
			try {
				await reader`ROLLBACK`;
			} finally {
				reader.release();
			}
		}
	} finally {
		await db.close();
	}
}, 15000);
