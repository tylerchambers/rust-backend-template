import { expect, test } from "bun:test";
import { createAdminClient } from "rust-backend-template-sdk";
import { AdminApi } from "../src/api";

const origin = "https://operator.test";
const token = "a".repeat(64);
const org = "eb5c0135-ac9b-4250-806c-b39da1c5fd9c";
test("SSO recovery requires an audit reason and uses only the operator host", async () => {
	const requests: Request[] = [];
	const client = createAdminClient(
		origin,
		() => token,
		async (req) => {
			requests.push(req);
			return new Response(null, { status: 204 });
		},
	);
	const api = new AdminApi(client, origin, () => token);
	await expect(api.recoverSso(org, "   ")).rejects.toThrow();
	expect(requests).toHaveLength(0);
	await api.recoverSso(org, "Issuer unavailable");
	expect(requests[0]?.url).toBe(
		`${origin}/v1/admin/organizations/${org}/sso/recover`,
	);
	expect(requests[0]?.headers.get("x-csrf-token")).toBe(token);
	expect(await requests[0]?.json()).toEqual({ reason: "Issuer unavailable" });
});
