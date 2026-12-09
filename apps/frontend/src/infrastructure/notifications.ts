import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import type { BackendClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { type WriteHeaders, writeHeaders } from "./browser";
import { nextIdCursor, workspacePageSize } from "./workspacePage";
import { workspaceBody } from "./workspaceResponse";

export type NotificationFilter = "active" | "dismissed" | "all";

const notificationFields = {
	id: z.uuid(),
	organization_id: z.uuid(),
	organization_name: z.string().nullable(),
	audience: z.enum(["organization", "user"]),
	recipient_user_id: z.uuid().nullable(),
	actor_id: z.uuid(),
	subject_id: z.uuid(),
	state: z.enum(["unread", "read", "dismissed"]),
	occurred_at: z.iso.datetime({ offset: true }),
};

const projectCreatedPayload = z
	.object({ project_name: z.string() })
	.transform(({ project_name }) => ({ projectName: project_name }));
const invitationAcceptedPayload = z
	.object({
		invitee_email: z.string(),
		is_admin: z.boolean(),
	})
	.transform(({ invitee_email, is_admin }) => ({
		inviteeEmail: invitee_email,
		isAdmin: is_admin,
	}));

const notification = z
	.discriminatedUnion("kind", [
		z.object({
			...notificationFields,
			kind: z.literal("project.created"),
			payload: projectCreatedPayload,
		}),
		z.object({
			...notificationFields,
			kind: z.literal("invitation.accepted"),
			payload: invitationAcceptedPayload,
		}),
	])
	.transform(
		({
			organization_id,
			organization_name,
			recipient_user_id,
			actor_id,
			subject_id,
			occurred_at,
			...row
		}) => ({
			...row,
			organizationId: organization_id,
			organizationName: organization_name,
			recipientUserId: recipient_user_id,
			actorId: actor_id,
			subjectId: subject_id,
			occurredAt: occurred_at,
		}),
	);

export type Notification = z.output<typeof notification>;

function notificationPage(filter: NotificationFilter) {
	return z
		.array(notification)
		.max(workspacePageSize)
		.refine(
			(rows) =>
				rows.every((row) =>
					filter === "active"
						? row.state !== "dismissed"
						: filter === "dismissed"
							? row.state === "dismissed"
							: true,
				),
			{ error: `Notification rows do not match the ${filter} filter` },
		);
}

export const notificationPrefix = ["workspace", "notifications"] as const;

export function notificationListKey(filter: NotificationFilter) {
	return [...notificationPrefix, filter] as const;
}

export function notificationList(
	client: BackendClient,
	filter: NotificationFilter = "active",
) {
	const page = notificationPage(filter);
	return infiniteQueryOptions({
		queryKey: notificationListKey(filter),
		initialPageParam: "",
		gcTime: 0,
		queryFn: async ({ pageParam, signal }) =>
			page.parse(
				workspaceBody(
					await client.GET("/v1/me/notifications", {
						params: {
							query: {
								filter,
								...(pageParam ? { after: pageParam } : {}),
							},
						},
						signal,
						cache: "no-store",
						redirect: "error",
					}),
				),
			),
		getNextPageParam: (rows) => nextIdCursor(rows),
	});
}

export const activeNotificationCountKey = [
	...notificationPrefix,
	"active-count",
] as const;

const activeCount = z.object({
	count: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
});

export function activeNotificationCount(client: BackendClient) {
	return queryOptions({
		queryKey: activeNotificationCountKey,
		gcTime: 0,
		queryFn: async ({ signal }) =>
			activeCount.parse(
				workspaceBody(
					await client.GET("/v1/me/notifications/active-count", {
						signal,
						cache: "no-store",
						redirect: "error",
					}),
				),
			).count,
	});
}

export async function dismissNotification(
	client: BackendClient,
	id: string,
	header: WriteHeaders = writeHeaders(),
): Promise<void> {
	workspaceBody(
		await client.POST("/v1/me/notifications/{notification}/dismiss", {
			params: { path: { notification: id }, header },
			redirect: "error",
		}),
	);
}
