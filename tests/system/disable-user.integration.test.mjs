import { expect, test } from "bun:test";
import { $ } from "bun";

const container = process.env.TEST_POSTGRES_CONTAINER;
if (!container) throw new Error("Run operator tests with just integration");
const script = await Bun.file(
	new URL("../../scripts/disable-user.sql", import.meta.url),
).text();

function sql(source, userId) {
	const args = userId ? ["-v", `user_id=${userId}`] : [];
	return $`docker exec -i ${container} psql -XqAt -v ON_ERROR_STOP=1 -U postgres -d template ${args} -f - < ${Buffer.from(source)}`.quiet();
}

test("containment revokes only the target's sessions and preserves revocation history on retry", async () => {
	const target = crypto.randomUUID();
	const other = crypto.randomUUID();
	await sql(`
		INSERT INTO users (id,email) VALUES ('${target}','${target}@example.test'), ('${other}','${other}@example.test');
		INSERT INTO sessions (id,user_id,token_hash) SELECT gen_random_uuid(),u,sha256(uuid_send(gen_random_uuid())) FROM unnest(ARRAY['${target}'::uuid,'${target}'::uuid,'${other}'::uuid]) AS u;
	`);
	const first = await sql(script, target);
	expect(first.stdout.toString()).toContain("newly revoked sessions: 2");
	const snapshot = () =>
		sql(
			`SELECT u.id,u.disabled,s.id,s.revoked_at FROM users u JOIN sessions s ON s.user_id=u.id WHERE u.id IN ('${target}','${other}') ORDER BY s.id`,
		).text();
	const contained = await snapshot();
	expect(contained).toContain(`${target}|t|`);
	expect(contained).toContain(`${other}|f|`);
	expect((await sql(script, target)).stdout.toString()).toContain(
		"newly revoked sessions: 0",
	);
	expect(await snapshot()).toBe(contained);
	expect(
		(
			await sql(
				`SELECT count(*) FROM sessions WHERE user_id='${other}' AND revoked_at IS NULL`,
			)
		)
			.text()
			.trim(),
	).toBe("1");
	expect(
		(
			await sql(
				`SELECT action,count(*) FROM identity_audit WHERE user_id='${target}' AND action IN ('identity.status_changed','session.revoked') GROUP BY action ORDER BY action`,
			)
		)
			.text()
			.trim(),
	).toBe("identity.status_changed|1\nsession.revoked|2");
	expect((await sql(script, crypto.randomUUID()).nothrow()).exitCode).not.toBe(
		0,
	);
});
