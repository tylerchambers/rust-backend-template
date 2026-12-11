import { expect, test } from "bun:test";
import { createBackendClient } from "../src/index";

test("typed errors and HTML pages follow the published contract", async () => {
	const origin = process.env.PUBLIC_ORIGIN ?? "http://localhost:58039";
	const client = createBackendClient({ baseUrl: origin, csrfToken: () => "" });
	const sessions = await client.GET("/v1/auth/sessions");
	expect(sessions.response.status).toBe(401);
	expect(sessions.error?.code).toBe("unauthenticated");
	const organization = await client.POST("/v1/organizations", {
		body: { name: "Forbidden" },
	});
	expect(organization.response.status).toBe(403);
	expect(organization.error?.code).toBe("forbidden");
	const bootstrap = await client.GET("/v1/auth/csrf");
	expect(bootstrap.response.status).toBe(204);
	expect(bootstrap.response.headers.getSetCookie()).toHaveLength(1);
});
