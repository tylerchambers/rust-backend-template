import type { CustomerClient } from "./index";

type Header = { Origin: string; "x-csrf-token": string };

/** Public sign-in and linking never select a tenant; work actions always identify one. */
export type FederationIntent =
	| { purpose: "sign_in"; organization_id?: string }
	| { purpose: "link"; organization_id?: never }
	| { purpose: "enroll" | "unlock" | "test"; organization_id: string };
export type MailboxIntent =
	| { purpose: "pending"; connection_id?: never }
	| {
			purpose: "link" | "disconnect" | "enroll" | "test";
			connection_id: string;
	  };

/** Start a browser attempt, without accepting caller-supplied redirect URIs or scopes. */
export function beginFederation(
	client: CustomerClient,
	header: Header,
	connection: string,
	intent: FederationIntent,
) {
	return client.POST("/v1/auth/federation/{connection}/start", {
		cache: "no-store",
		redirect: "error",
		params: { header, path: { connection } },
		body: {
			purpose: intent.purpose,
			...(intent.organization_id !== undefined && {
				organization_id: intent.organization_id,
			}),
		},
	});
}

/** Request mailbox proof for one action; pending proof is selected by the browser cookie. */
export function requestFederationMailbox(
	client: CustomerClient,
	header: Header,
	email: string,
	intent: MailboxIntent,
) {
	return client.POST("/v1/auth/federation/mailbox", {
		cache: "no-store",
		redirect: "error",
		params: { header },
		body: {
			purpose: intent.purpose,
			email: email.trim(),
			...(intent.purpose !== "pending" && {
				connection_id: intent.connection_id,
			}),
		},
	});
}
