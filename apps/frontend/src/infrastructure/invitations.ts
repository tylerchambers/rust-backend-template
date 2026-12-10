import { infiniteQueryOptions } from "@tanstack/react-query";
import type { CustomerClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { type InvitationDraft, invitationStatus } from "../domain/team";
import { workspaceName } from "../domain/workspace";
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

export function invitationList(client: CustomerClient, organizationId: string) {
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
				inviter_name: z.string().min(1),
				work_sso_required: z.boolean(),
				is_admin: z.boolean(),
				expires_at: z.iso.datetime({ offset: true }),
			})
			.transform((row) => ({
				id: row.id,
				organizationId: row.organization_id,
				organizationName: row.organization_name,
				inviterName: row.inviter_name,
				workSsoRequired: row.work_sso_required,
				isAdmin: row.is_admin,
				expiresAt: row.expires_at,
			})),
	)
	.max(workspacePageSize);

export const receivedInvitationsKey = [
	"workspace",
	"received-invitations",
] as const;

export function receivedInvitations(client: CustomerClient, mailbox: string) {
	return infiniteQueryOptions({
		queryKey: [...receivedInvitationsKey, mailbox],
		initialPageParam: "",
		gcTime: 0,
		refetchOnWindowFocus: true,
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
		refetchInterval: ({ state }) => {
			const now = Date.now();
			let delay = 30_000;
			for (const page of state.data?.pages ?? []) {
				for (const offer of page) {
					const remaining = Date.parse(offer.expiresAt) - now;
					if (remaining > 0) delay = Math.min(delay, remaining);
				}
			}
			return Math.max(1_000, delay);
		},
	});
}

export async function declineInvitation(
	client: CustomerClient,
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
	client: CustomerClient,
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
	client: CustomerClient,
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
	client: CustomerClient,
	id: string,
	header: WriteHeaders = writeHeaders(),
): Promise<void> {
	workspaceBody(
		await client.POST("/v1/me/invitations/{invitation}/accept", {
			params: { path: { invitation: id }, header },
			redirect: "error",
		}),
	);
}
