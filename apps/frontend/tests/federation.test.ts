import { expect, test } from "bun:test";
import {
	beginFederation,
	createCustomerClient,
	requestFederationMailbox,
} from "rust-backend-template-sdk";
import { Federation } from "../src/infrastructure/federation";

const origin = "https://desk.test";
const header = { Origin: origin, "x-csrf-token": "a".repeat(64) };
const org = "143ca191-b6b9-4b14-93f0-9e92f0b29a7d";
function fixture(...responses: Response[]) {
	const requests: Request[] = [];
	const client = createCustomerClient(
		origin,
		() => header["x-csrf-token"],
		async (request) => {
			requests.push(request);
			const response = responses.shift();
			if (!response) throw new Error("Unexpected request");
			return response;
		},
	);
	return { api: new Federation(client, () => header), requests };
}

test("starts an arbitrary configured provider using only its id and a closed purpose", async () => {
	const provider = { id: "company-login", label: "Company Login" };
	const url = "https://identity.test/authorize";
	const { api, requests } = fixture(
		Response.json([provider]),
		Response.json({ url }),
	);
	expect(await api.connections(AbortSignal.timeout(5000))).toEqual([provider]);
	expect(await api.start(provider.id, { purpose: "sign_in" })).toBe(url);
	const [list, start] = requests;
	expect(list?.url).toBe(`${origin}/v1/auth/connections`);
	expect(start?.url).toBe(`${origin}/v1/auth/federation/company-login/start`);
	expect(start?.method).toBe("POST");
	expect(start?.redirect).toBe("error");
	expect(start?.headers.get("x-csrf-token")).toBe(header["x-csrf-token"]);
	expect(await start?.json()).toEqual({ purpose: "sign_in" });
});

test("never navigates to a script URL from a malformed start response", async () => {
	const { api } = fixture(Response.json({ url: "javascript:void(0)" }));
	await expect(
		api.start("company", { purpose: "unlock", organization_id: org }),
	).rejects.toThrow();
});
test("first use requests a purpose-bound mailbox proof and never confirms on inspection", async () => {
	const pending = {
		connection: { id: "code", label: "Code host" },
		account_label: "octocat",
	};
	const { api, requests } = fixture(
		new Response(null, { status: 202 }),
		Response.json(pending),
		new Response(null, { status: 204 }),
		new Response(null, { status: 204 }),
	);
	await api.mailbox("owner@example.test", { purpose: "pending" });
	expect(await requests[0]?.json()).toEqual({
		email: "owner@example.test",
		purpose: "pending",
	});
	expect(new URL(requests[0]?.url ?? "").pathname).toBe(
		"/v1/auth/federation/mailbox",
	);
	expect(await api.pending(new AbortController().signal)).toEqual(pending);
	expect(requests[1]?.method).toBe("GET");
	await api.confirmPending();
	expect(requests[2]?.method).toBe("POST");
	expect(await api.pending(new AbortController().signal)).toBeNull();
});
test("sign-in methods are account-bound and disconnect uses the selected connection", async () => {
	const linked = [{ id: "code", label: "Code host" }];
	const { api, requests } = fixture(
		Response.json({ email: "verified@example.test", linked }),
		new Response(null, { status: 202 }),
		new Response(null, { status: 204 }),
	);
	expect(await api.methods(new AbortController().signal)).toEqual({
		email: "verified@example.test",
		linked,
	});
	await api.mailbox("verified@example.test", {
		purpose: "disconnect",
		connection_id: "code",
	});
	expect(await requests[1]?.json()).toEqual({
		purpose: "disconnect",
		connection_id: "code",
		email: "verified@example.test",
	});
	await api.disconnect("code");
	expect(requests[2]?.url).toBe(
		`${origin}/v1/account/sign-in-methods/code/disconnect`,
	);
	expect(requests[2]?.method).toBe("POST");
});
test("organization policy changes and binding resets target the selected tenant and connection", async () => {
	const sso = {
		connections: [{ id: "work", label: "Acme" }],
		required: "work",
	};
	const { api, requests } = fixture(
		Response.json(sso),
		...Array.from({ length: 3 }, () => new Response(null, { status: 204 })),
	);
	expect(await api.organization(org, new AbortController().signal)).toEqual(
		sso,
	);
	await api.require(org, "work");
	await api.disable(org);
	await api.reset(org, "work", "member-id");
	expect(requests.map((r) => new URL(r.url).pathname)).toEqual(
		["", "/require", "/disable", "/reset"].map(
			(s) => `/v1/organizations/${org}/sso${s}`,
		),
	);
	expect(await requests[1]?.json()).toEqual({ connection_id: "work" });
	expect(requests[2]?.body).toBeNull();
	expect(await requests[3]?.json()).toEqual({
		connection_id: "work",
		user_id: "member-id",
	});
});
test("typed SDK ceremonies send only registered IDs and the selected purpose, never caller redirect metadata", async () => {
	const sent: Request[] = [];
	const client = createCustomerClient(
		origin,
		() => header["x-csrf-token"],
		async (request) => {
			sent.push(request);
			return Response.json({ url: "https://identity.test/authorize" });
		},
	);
	const intent = {
		purpose: "test",
		organization_id: org,
		redirect: "https://untrusted.invalid/",
	} as const;
	await beginFederation(client, header, "registered", intent);
	await requestFederationMailbox(client, header, "verified@example.test", {
		...intent,
		connection_id: "registered",
	});
	expect(await sent[0]?.json()).toEqual({
		purpose: "test",
		organization_id: org,
	});
	expect(await sent[1]?.json()).toEqual({
		purpose: "test",
		connection_id: "registered",
		email: "verified@example.test",
	});
});
test("a queued response is not presented as a completed disconnect", async () => {
	const { api } = fixture(new Response(null, { status: 202 }));
	await expect(api.disconnect("code")).rejects.toThrow();
});
