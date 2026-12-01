import { infiniteQueryOptions } from "@tanstack/react-query";
import type { BackendClient } from "rust-backend-template-sdk";
import { z } from "zod";
import {
	type InvitationDraft,
	type InvitationLink,
	invitationStatus,
} from "../domain/team";
import { workspaceName } from "../domain/workspace";
import { AuthenticationError } from "./authentication";
import { type WriteHeaders, writeHeaders } from "./browser";
import { nextIdCursor, workspacePageSize } from "./workspacePage";
import { workspaceBody } from "./workspaceResponse";

const invitationId = z.object({ id: z.uuid() });
const invitationsPage = z
	.array(
		invitationId
			.extend({
				email: z.string().min(1).max(254),
				is_admin: z.boolean(),
				status: invitationStatus,
				expires_at: z.iso.datetime({ offset: true }),
			})
			.transform(({ expires_at, is_admin, ...row }) => ({
				...row,
				isAdmin: is_admin,
				expiresAt: expires_at,
			})),
	)
	.max(workspacePageSize);

export function invitationListKey(organizationId: string) {
	return ["workspace", "invitations", organizationId] as const;
}

export function invitationList(client: BackendClient, organizationId: string) {
	return infiniteQueryOptions({
		queryKey: invitationListKey(organizationId),
		initialPageParam: "",
		gcTime: 0,
		queryFn: async ({ pageParam, signal }) =>
			invitationsPage.parse(
				workspaceBody(
					await client.GET("/v1/organizations/{organization}/invitations", {
						params: {
							path: { organization: organizationId },
							query: pageParam ? { after: pageParam } : {},
						},
						signal,
						cache: "no-store",
						redirect: "error",
					}),
				),
			),
		getNextPageParam: (page) => nextIdCursor(page),
	});
}

const receivedPage = z
	.array(
		invitationId
			.extend({
				organization_id: z.uuid(),
				organization_name: workspaceName,
				is_admin: z.boolean(),
				expires_at: z.iso.datetime({ offset: true }),
			})
			.transform((row) => ({
				id: row.id,
				organizationId: row.organization_id,
				organizationName: row.organization_name,
				isAdmin: row.is_admin,
				expiresAt: row.expires_at,
			})),
	)
	.max(workspacePageSize);

export const receivedInvitationsKey = [
	"workspace",
	"received-invitations",
] as const;

export function receivedInvitations(client: BackendClient) {
	return infiniteQueryOptions({
		queryKey: receivedInvitationsKey,
		initialPageParam: "",
		gcTime: 0,
		queryFn: async ({ pageParam, signal }) =>
			receivedPage.parse(
				workspaceBody(
					await client.GET("/v1/me/invitations", {
						params: { query: pageParam ? { after: pageParam } : {} },
						signal,
						cache: "no-store",
						redirect: "error",
					}),
				),
			),
		getNextPageParam: (page) => nextIdCursor(page),
	});
}

export async function declineInvitation(
	client: BackendClient,
	id: string,
	header: WriteHeaders = writeHeaders(),
): Promise<void> {
	workspaceBody(
		await client.POST("/v1/me/invitations/{invitation}/decline", {
			params: { path: { invitation: id }, header },
			redirect: "error",
		}),
	);
}

export async function createInvitation(
	client: BackendClient,
	organizationId: string,
	draft: InvitationDraft,
	header: WriteHeaders = writeHeaders(),
): Promise<void> {
	const result = await client.POST(
		"/v1/organizations/{organization}/invitations",
		{
			params: { path: { organization: organizationId }, header },
			body: { email: draft.email, is_admin: draft.isAdmin },
			redirect: "error",
		},
	);
	invitationId.parse(workspaceBody(result));
}

export async function revokeInvitation(
	client: BackendClient,
	organizationId: string,
	id: string,
	header: WriteHeaders = writeHeaders(),
): Promise<void> {
	workspaceBody(
		await client.POST(
			"/v1/organizations/{organization}/invitations/{invitation}/revoke",
			{
				params: {
					path: { organization: organizationId, invitation: id },
					header,
				},
				redirect: "error",
			},
		),
	);
}

export async function acceptInvitation(
	client: BackendClient,
	link: InvitationLink,
	header: WriteHeaders = writeHeaders(),
): Promise<void> {
	const { response } = await client.POST(
		"/v1/organizations/{organization}/invitations/{invitation}/accept",
		{
			params: {
				path: {
					organization: link.organizationId,
					invitation: link.invitationId,
				},
				header,
			},
			body: { token: link.token },
			parseAs: "text",
			redirect: "error",
		},
	);
	switch (response.status) {
		case 204:
			return;
		case 401:
			throw new AuthenticationError(
				"Sign in with the invited email address, then accept this invitation.",
				401,
			);
		case 403:
			throw new AuthenticationError(
				"This invitation is no longer available or belongs to a different email address.",
				403,
			);
		case 429:
			throw new AuthenticationError(
				"Too many requests. Wait a little before trying again.",
				429,
			);
		default:
			throw new AuthenticationError(
				"The invitation could not be accepted. Please try again.",
				response.status,
			);
	}
}
