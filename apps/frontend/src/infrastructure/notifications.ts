import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import type { CustomerClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { type WriteHeaders, writeHeaders } from "./browser";
import { workspacePageSize } from "./workspacePage";
import { workspaceBody } from "./workspaceResponse";

export type NotificationFilter = "active" | "dismissed" | "all";

const notificationFields = {
	id: z.uuid(),
	organization_id: z.uuid(),
	organization_name: z.string().nullable(),
	audience: z.enum(["organization", "user", "mailbox"]),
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

const receivedInvitationFields = {
	...notificationFields,
	kind: z.literal("invitation.received"),
	organization_name: z.string().min(1),
};
const invitationSender = z.object({ inviter_name: z.string().min(1) });

const notification = z
	.discriminatedUnion("kind", [
		z.object({
			...notificationFields,
			kind: z.literal("project.created"),
			payload: projectCreatedPayload,
		}),
		z.discriminatedUnion("audience", [
			z.object({
				...receivedInvitationFields,
				audience: z.literal("mailbox"),
				recipient_user_id: z.null(),
				payload: invitationSender.transform(({ inviter_name }) => ({
					inviterName: inviter_name,
				})),
			}),
			z.object({
				...receivedInvitationFields,
				audience: z.literal("user"),
				recipient_user_id: z.uuid(),
				state: z.literal("dismissed"),
				payload: invitationSender
					.extend({ outcome: z.enum(["accepted", "declined"]) })
					.transform(({ inviter_name, outcome }) => ({
						inviterName: inviter_name,
						outcome,
					})),
			}),
		]),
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

export function notificationList(
	client: CustomerClient,
	mailbox: string,
	filter: NotificationFilter = "active",
) {
	const page = notificationPage(filter);
	return infiniteQueryOptions({
		queryKey: [...notificationPrefix, mailbox, filter],
		initialPageParam: "",
		gcTime: 0,
		refetchInterval: 30_000,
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
		getNextPageParam: (rows) => {
			const last = rows.at(-1);
			return rows.length === workspacePageSize && last
				? `${last.occurredAt},${last.id}`
				: undefined;
		},
	});
}

const activeCount = z.object({
	count: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
});

export function activeNotificationCount(
	client: CustomerClient,
	mailbox: string,
) {
	return queryOptions({
		queryKey: [...notificationPrefix, mailbox, "active-count"],
		gcTime: 0,
		refetchInterval: 30_000,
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
	client: CustomerClient,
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
