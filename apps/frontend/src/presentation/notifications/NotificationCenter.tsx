import { type DataColumn, DataTable } from "@repo/ui/components/data-table";
import { PageHeader } from "@repo/ui/components/page-header";
import {
	Tabs,
	TabsContent,
	TabsList,
	TabsTrigger,
} from "@repo/ui/components/ui/tabs";
import { useInfiniteQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { type JSX, useMemo, useRef } from "react";
import { useAccountSession } from "../../application/accountSession";
import { useBackend } from "../../application/backend";
import {
	type Notification,
	type NotificationFilter,
	notificationList,
} from "../../infrastructure/notifications";
import { PagedQuery } from "../shared/PagedQuery";
import { InvitationStatusBadge } from "../shared/StatusBadge";
import {
	DismissNotification,
	NotificationSubject,
	NotificationTime,
	notificationRole,
} from "./NotificationItem";

const route = getRouteApi("/notifications");
const stateLabels = {
	unread: "Unread",
	read: "Read",
	dismissed: "Dismissed",
} satisfies Record<Notification["state"], string>;

const filters = [
	{
		value: "active",
		label: "Active",
		empty: "No active notifications.",
	},
	{
		value: "dismissed",
		label: "Dismissed",
		empty: "No dismissed notifications.",
	},
	{ value: "all", label: "All", empty: "No notifications yet." },
] as const satisfies readonly {
	value: NotificationFilter;
	label: string;
	empty: string;
}[];

export function NotificationCenter(): JSX.Element {
	const client = useBackend();
	const { account } = useAccountSession();
	const { filter } = route.useSearch();
	const navigate = route.useNavigate();
	const selectedFilter = filter ?? "active";
	const selectedTab = useRef<HTMLButtonElement>(null);
	const notifications = useInfiniteQuery(
		notificationList(client, account.email, selectedFilter),
	);
	const columns = useMemo<DataColumn<Notification>[]>(
		() => [
			{
				id: "subject",
				header: "Notification",
				meta: { kind: "primary" },
				cell: ({ row: { original } }) => {
					const role = notificationRole(original);
					return (
						<>
							<NotificationSubject notification={original} />
							{role && (
								<p className="text-xs font-normal text-secondary-foreground">
									Role: {role}
								</p>
							)}
						</>
					);
				},
			},
			{
				accessorKey: "organizationName",
				header: "Organization",
				meta: { mobileLabel: "Organization", headerClassName: "w-36" },
				cell: ({ row }) =>
					row.original.organizationName ?? "Organization unavailable",
			},
			{
				accessorKey: "occurredAt",
				header: "Received",
				meta: {
					mobileLabel: "Received",
					headerClassName: "w-48",
					cellClassName: "text-muted-foreground",
				},
				cell: ({ row }) => <NotificationTime notification={row.original} />,
			},
			{
				accessorKey: "state",
				header: "Status",
				meta: { mobileLabel: "Status", headerClassName: "w-24" },
				cell: ({ row: { original } }) =>
					original.kind === "invitation.received" &&
					original.audience === "user" ? (
						<InvitationStatusBadge status={original.payload.outcome} />
					) : (
						stateLabels[original.state]
					),
			},
			{
				id: "actions",
				header: "Actions",
				meta: { kind: "actions" },
				cell: ({ row }) =>
					row.original.state !== "dismissed" && (
						<DismissNotification
							notification={row.original}
							fallback={selectedTab}
						/>
					),
			},
		],
		[],
	);

	return (
		<Tabs
			value={selectedFilter}
			onValueChange={(next) => {
				if (next !== "active" && next !== "dismissed" && next !== "all") return;
				void navigate({
					search: next === "active" ? {} : { filter: next },
					replace: true,
				});
			}}
		>
			<PageHeader
				title="Notifications"
				actions={
					<TabsList aria-label="Notification filters">
						{filters.map(({ value, label }) => (
							<TabsTrigger
								key={value}
								value={value}
								ref={selectedFilter === value ? selectedTab : undefined}
							>
								{label}
							</TabsTrigger>
						))}
					</TabsList>
				}
			/>
			{filters.map(({ value, empty }) => (
				<TabsContent key={value} value={value}>
					{selectedFilter === value && (
						<section
							aria-label="Notifications"
							aria-busy={notifications.isFetching}
						>
							<PagedQuery
								query={notifications}
								errorTitle="Could not load notifications"
								loadMoreErrorTitle="Could not load more notifications"
								loadingText="Loading notifications…"
								loadMoreLabel="Load more notifications"
							>
								{(rows) => (
									<DataTable
										label="Notifications"
										data={rows}
										columns={columns}
										getRowId={(notification) => notification.id}
										narrowLayout="stacked"
										empty={empty}
									/>
								)}
							</PagedQuery>
						</section>
					)}
				</TabsContent>
			))}
		</Tabs>
	);
}
