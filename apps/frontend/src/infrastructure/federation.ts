import {
	beginFederation,
	type CustomerClient,
	type FederationIntent,
	type MailboxIntent,
	requestFederationMailbox,
} from "rust-backend-template-sdk";
import { z } from "zod";
import { type WriteHeaders, writeHeaders } from "./browser";
import { requireStatus, workspaceBody } from "./workspaceResponse";

const connection = z.object({
	id: z.string().min(1),
	label: z.string().min(1),
});
export type Connection = z.output<typeof connection>;
export type { MailboxIntent } from "rust-backend-template-sdk";

const pendingIdentity = z.object({
	connection,
	account_label: z.string().nullable(),
});
const signInMethods = z.object({
	email: z.string().min(1),
	linked: connection.array(),
});
const organizationSso = z.object({
	connections: connection.array(),
	required: z.string().nullable(),
});
const authorization = z.object({ url: z.url({ protocol: /^https$/ }) });
const options = { cache: "no-store", redirect: "error" } as const;

/** Customer-only adapter. Reads are uncached; writes use the existing client's CSRF middleware. */
export class Federation {
	constructor(
		private readonly client: CustomerClient,
		private readonly headers: () => WriteHeaders = writeHeaders,
	) {}
	async connections(signal: AbortSignal): Promise<Connection[]> {
		const result = await this.client.GET("/v1/auth/connections", {
			...options,
			signal,
		});
		return connection.array().parse(workspaceBody(result));
	}
	async start(id: string, intent: FederationIntent): Promise<string> {
		const result = await beginFederation(
			this.client,
			this.headers(),
			id,
			intent,
		);
		return authorization.parse(workspaceBody(result)).url;
	}
	async mailbox(email: string, intent: MailboxIntent): Promise<void> {
		const { response } = await requestFederationMailbox(
			this.client,
			this.headers(),
			email,
			intent,
		);
		requireStatus(response, 202);
	}
	async pending(signal: AbortSignal) {
		const result = await this.client.GET("/v1/auth/federation/pending", {
			...options,
			signal,
		});
		if (result.response.status === 204) return null;
		return pendingIdentity.parse(workspaceBody(result));
	}
	async confirmPending(): Promise<void> {
		const { response } = await this.client.POST("/v1/auth/federation/pending", {
			...options,
			params: { header: this.headers() },
		});
		requireStatus(response, 204);
	}
	async methods(signal: AbortSignal) {
		const result = await this.client.GET("/v1/account/sign-in-methods", {
			...options,
			signal,
		});
		return signInMethods.parse(workspaceBody(result));
	}
	async disconnect(connection: string): Promise<void> {
		const { response } = await this.client.POST(
			"/v1/account/sign-in-methods/{connection}/disconnect",
			{ ...options, params: { path: { connection }, header: this.headers() } },
		);
		requireStatus(response, 204);
	}
	async organization(organization: string, signal: AbortSignal) {
		const result = await this.client.GET(
			"/v1/organizations/{organization}/sso",
			{ ...options, params: { path: { organization } }, signal },
		);
		return organizationSso.parse(workspaceBody(result));
	}
	private policyParams(organization: string) {
		return { path: { organization }, header: this.headers() };
	}
	async require(organization: string, connectionId: string): Promise<void> {
		const { response } = await this.client.POST(
			"/v1/organizations/{organization}/sso/require",
			{
				...options,
				params: this.policyParams(organization),
				body: { connection_id: connectionId },
			},
		);
		requireStatus(response, 204, {
			403: "Verify your current sign-in and test the selected connection before requiring it.",
		});
	}
	async disable(organization: string): Promise<void> {
		const { response } = await this.client.POST(
			"/v1/organizations/{organization}/sso/disable",
			{ ...options, params: this.policyParams(organization) },
		);
		requireStatus(response, 204);
	}
	async reset(
		organization: string,
		connectionId: string,
		userId: string,
	): Promise<void> {
		const { response } = await this.client.POST(
			"/v1/organizations/{organization}/sso/reset",
			{
				...options,
				params: this.policyParams(organization),
				body: { connection_id: connectionId, user_id: userId },
			},
		);
		requireStatus(response, 204);
	}
}
