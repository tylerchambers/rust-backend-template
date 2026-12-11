import { expect, test } from "bun:test";
import { z } from "zod";
import { createBackendClient } from "../src/index";

/** Token for the integration stack's simulated CAPTCHA provider (`CAPTCHA_PROVIDER=simulated`). */
function simulatedCaptcha(action: "sign_in" | "invitation"): {
	header: { "x-captcha-token": string };
} {
	const nonce = crypto.randomUUID().replaceAll("-", "");
	return {
		header: { "x-captcha-token": `sim1.${action}.${Date.now()}.${nonce}` },
	};
}

async function mailboxChallenge(email: string, subject: string) {
	const mail = process.env.MAILPIT_URL ?? "http://127.0.0.1:58029";
	const listing = z
		.object({
			messages: z.array(
				z.object({
					ID: z.string(),
					Subject: z.string(),
					To: z.array(z.object({ Address: z.string() })),
				}),
			),
		})
		.parse(await (await fetch(`${mail}/api/v1/messages`)).json());
	const message = listing.messages.find(
		(item) =>
			item.Subject === subject && item.To.some((to) => to.Address === email),
	);
	if (!message) throw new Error(`Missing message: ${subject}`);
	const content = z
		.object({ Text: z.string() })
		.parse(await (await fetch(`${mail}/api/v1/message/${message.ID}`)).json());
	const token = /\/sign-in#([a-f0-9]{64})\s*$/m.exec(content.Text)?.[1];
	const code = /^Or enter this code on the sign-in page: ([0-9]{6})\r?$/m.exec(
		content.Text,
	)?.[1];
	if (!token || !code)
		throw new Error(`Missing sign-in link or code: ${subject}`);
	return { token, code };
}

test("generated client reads its account, project, and tenant administration data", async () => {
	const origin = process.env.PUBLIC_ORIGIN ?? "http://localhost:58039";
	const cookies = new Map<string, string>();
	const captureCookies = (response: Response): void => {
		for (const header of response.headers.getSetCookie()) {
			const pair = header.split(";", 1)[0];
			if (!pair) throw new Error("Missing cookie pair");
			const separator = pair.indexOf("=");
			cookies.set(pair.slice(0, separator), pair.slice(separator + 1));
		}
	};
	captureCookies(await fetch(`${origin}/v1/auth/csrf`));
	const client = createBackendClient({
		baseUrl: origin,
		csrfToken: () => cookies.get("__Host-csrf") ?? "",
	});
	client.use({
		onRequest({ request }) {
			request.headers.set(
				"Cookie",
				[...cookies].map(([key, value]) => `${key}=${value}`).join("; "),
			);
			return request;
		},
		onResponse({ response }) {
			captureCookies(response);
			return response;
		},
	});
	const email = `${crypto.randomUUID()}@example.test`;
	const signIn = async (method: "link" | "code", subject: string) => {
		const requested = await client.POST("/v1/auth/request", {
			params: simulatedCaptcha("sign_in"),
			body: { email },
		});
		expect(requested.response.status).toBe(202);
		const { token, code } = await mailboxChallenge(email, subject);
		const login = await client.POST("/v1/auth/confirm", {
			body: method === "link" ? { token } : { email, code },
		});
		expect(login.response.status).toBe(200);
		if (!login.data) throw new Error("Login returned no account");
		return { user_id: login.data.user_id, email };
	};
	const account = await signIn("link", "Welcome to Project desk");
	const me = await client.GET("/v1/me");
	expect(me.data).toEqual(account);
	expect(me.response.headers.get("cache-control")).toBe("no-store");
	const organization = await client.POST("/v1/organizations", {
		body: { name: "SDK tenant" },
	});
	if (!organization.data) throw new Error("Organization creation failed");
	const params = {
		path: { organization: organization.data.id },
	};
	const orgDetail = await client.GET("/v1/organizations/{organization}", {
		params: { path: params.path },
	});
	expect(orgDetail.data).toEqual({
		id: organization.data.id,
		name: "SDK tenant",
		is_admin: true,
		can_leave: false,
	});
	const project = await client.POST(
		"/v1/organizations/{organization}/projects",
		{ params, body: { name: "SDK project" } },
	);
	expect(project.response.status).toBe(201);
	if (!project.data) throw new Error("Project creation returned no project");
	const detail = await client.GET(
		"/v1/organizations/{organization}/projects/{project}",
		{ params: { path: { ...params.path, project: project.data.id } } },
	);
	expect(detail.data).toEqual(project.data);
	const listingResult = await client.GET(
		"/v1/organizations/{organization}/projects",
		{ params: { path: params.path } },
	);
	expect(listingResult.data?.[0]?.name).toBe("SDK project");
	const directory = await client.GET(
		"/v1/organizations/{organization}/member-directory",
		{ params: { path: params.path } },
	);
	expect(directory.data).toEqual([{ ...account, is_admin: true }]);
	const events = await client.GET(
		"/v1/organizations/{organization}/audit-events",
		{ params: { path: params.path } },
	);
	const created = events.data?.find(
		(event) => event.action === "project.created",
	);
	expect(created?.actor_id).toBe(account.user_id);
	expect(created?.subject).toBe(project.data.id);

	const invitee = `${crypto.randomUUID()}@example.test`;
	const invitation = await client.POST(
		"/v1/organizations/{organization}/invitations",
		{
			params: { ...params, ...simulatedCaptcha("invitation") },
			body: { email: invitee, is_admin: false },
		},
	);
	if (!invitation.data) throw new Error("Invitation creation returned no ID");
	const invitations = await client.GET(
		"/v1/organizations/{organization}/invitations",
		{ params: { path: params.path } },
	);
	const pending = invitations.data?.[0];
	expect(pending?.id).toBe(invitation.data.id);
	expect(pending?.email).toBe(invitee);
	expect(pending?.is_admin).toBe(false);
	expect(pending?.status).toBe("pending");
	const rest = await client.GET(
		"/v1/organizations/{organization}/invitations",
		{ params: { path: params.path, query: { after: invitation.data.id } } },
	);
	expect(rest.data).toEqual([]);
	const revocation = await client.POST(
		"/v1/organizations/{organization}/invitations/{invitation}/revoke",
		{
			params: {
				path: { ...params.path, invitation: invitation.data.id },
			},
		},
	);
	expect(revocation.response.status).toBe(204);
	expect((await client.POST("/v1/auth/logout")).response.status).toBe(204);
	expect(await signIn("code", "Sign in to Project desk")).toEqual(account);
	const sessions = await client.GET("/v1/auth/sessions");
	expect(sessions.data).toHaveLength(1);
	const session = sessions.data?.[0];
	if (!session) throw new Error("Returning client has no active session");
	expect(session.is_current).toBe(true);
	for (const [id, status] of [
		[crypto.randomUUID(), 404],
		[session.id, 204],
	] as const) {
		const revoked = await client.POST("/v1/auth/sessions/{session}/revoke", {
			params: { path: { session: id } },
		});
		expect(revoked.response.status).toBe(status);
	}
	expect((await client.GET("/v1/me")).error?.code).toBe("unauthenticated");
}, 15000);
