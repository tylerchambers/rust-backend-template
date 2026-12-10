import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import type { CustomerClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { workspaceName } from "../domain/workspace";
import { type WriteHeaders, writeHeaders } from "./browser";
import { nextIdCursor, workspacePageSize } from "./workspacePage";
import { type StatusCopy, workspaceBody } from "./workspaceResponse";

const leaveOrganizationCopy: StatusCopy = {
	409: "You can’t leave because you’re the only active administrator. Invite or promote another member to admin first.",
};

const createdOrganization = z.object({ id: z.uuid() });
const organizationSummary = createdOrganization.extend({
	name: workspaceName,
	is_admin: z.boolean(),
});
const organizationsPage = z
	.array(
		organizationSummary
			.extend({ work_sso_required: z.boolean() })
			.transform(({ id, name, is_admin, work_sso_required }) => ({
				workSsoRequired: work_sso_required,
				id,
				name,
				isAdmin: is_admin,
			})),
	)
	.max(workspacePageSize);
const organizationSchema = organizationSummary
	.extend({ can_leave: z.boolean() })
	.transform(({ id, name, is_admin, can_leave }) => ({
		id,
		name,
		isAdmin: is_admin,
		canLeave: can_leave,
	}));
export type Organization = z.output<typeof organizationSchema>;

export const organizationListKey = ["workspace", "organizations"] as const;
export const organizationDetailPrefix = ["workspace", "organization"] as const;

export function organizationDetailKey(organizationId: string) {
	return [...organizationDetailPrefix, organizationId] as const;
}

export function organizationDetail(
	client: CustomerClient,
	organizationId: string,
) {
	return queryOptions({
		queryKey: organizationDetailKey(organizationId),
		gcTime: 0,
		queryFn: async ({ signal }) =>
			organizationSchema
				.refine((org) => org.id === organizationId)
				.parse(
					workspaceBody(
						await client.GET("/v1/organizations/{organization}", {
							params: { path: { organization: organizationId } },
							signal,
							cache: "no-store",
							redirect: "error",
						}),
					),
				),
	});
}

export function organizationList(client: CustomerClient, archived = false) {
	return infiniteQueryOptions({
		queryKey: [...organizationListKey, archived] as const,
		initialPageParam: "",
		gcTime: 0,
		queryFn: async ({ pageParam, signal }) =>
			organizationsPage.parse(
				workspaceBody(
					await client.GET("/v1/organizations", {
						params: {
							query: {
								...(archived && { archived }),
								...(pageParam && { after: pageParam }),
							},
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

export async function createOrganization(
	client: CustomerClient,
	name: string,
): Promise<string> {
	const result = await client.POST("/v1/organizations", {
		params: { header: writeHeaders() },
		body: { name },
		redirect: "error",
	});
	return createdOrganization.parse(workspaceBody(result)).id;
}

export async function renameOrganization(
	client: CustomerClient,
	organizationId: string,
	name: string,
	header: WriteHeaders = writeHeaders(),
): Promise<void> {
	workspaceBody(
		await client.PATCH("/v1/organizations/{organization}", {
			params: { path: { organization: organizationId }, header },
			body: { name },
			redirect: "error",
		}),
	);
}

export async function changeOrganizationArchive(
	client: CustomerClient,
	organizationId: string,
	action: "archive" | "restore",
	header: WriteHeaders = writeHeaders(),
): Promise<void> {
	workspaceBody(
		await client.POST(`/v1/organizations/{organization}/${action}`, {
			params: { path: { organization: organizationId }, header },
			redirect: "error",
		}),
	);
}

export async function leaveOrganization(
	client: CustomerClient,
	organizationId: string,
	header: WriteHeaders = writeHeaders(),
): Promise<void> {
	workspaceBody(
		await client.POST("/v1/organizations/{organization}/leave", {
			params: { path: { organization: organizationId }, header },
			redirect: "error",
		}),
		leaveOrganizationCopy,
	);
}
