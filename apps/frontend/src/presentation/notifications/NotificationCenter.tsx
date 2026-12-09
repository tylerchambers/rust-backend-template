import { useInfiniteQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import type { JSX } from "react";
import { useAccountSession } from "../../application/accountSession";
import { useBackend } from "../../application/backend";
import {
	Tabs,
	TabsContent,
	TabsList,
	TabsTrigger,
} from "../../components/ui/tabs";
import {
	type NotificationFilter,
	notificationList,
} from "../../infrastructure/notifications";
import { PagedQuery } from "../shared/PagedQuery";
import { PageHeader } from "../shared/PageHeader";
import { NotificationItem } from "./NotificationItem";

const route = getRouteApi("/notifications");

const emptyMessages: Record<NotificationFilter, string> = {
	active: "No recent organization activity.",
	dismissed: "No dismissed notifications.",
	all: "No organization activity yet.",
};

export function NotificationCenter(): JSX.Element {
	const client = useBackend();
	const { account } = useAccountSession();
	const { filter } = route.useSearch();
	const navigate = route.useNavigate();
	const selectedFilter = filter ?? "active";
	const notifications = useInfiniteQuery(
		notificationList(client, account.email, selectedFilter),
	);

	return (
		<div className="space-y-6">
			<PageHeader
				title="Notifications"
				description="Review your invitations and organization activity."
			/>
			<Tabs
				value={selectedFilter}
				onValueChange={(next) => {
					if (next !== "active" && next !== "dismissed" && next !== "all")
						return;
					void navigate({
						search: next === "active" ? {} : { filter: next },
						replace: true,
					});
				}}
			>
				<TabsList aria-label="Notification filters">
					<TabsTrigger value="active">Active</TabsTrigger>
					<TabsTrigger value="dismissed">Dismissed</TabsTrigger>
					<TabsTrigger value="all">Active + dismissed</TabsTrigger>
				</TabsList>
				<TabsContent value={selectedFilter} className="space-y-6">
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
							{(rows) =>
								rows.length === 0 ? (
									<div className="rounded-lg border bg-card px-4 py-8 text-center text-sm text-muted-foreground">
										{emptyMessages[selectedFilter]}
									</div>
								) : (
									<div className="overflow-hidden rounded-lg border bg-card">
										<ol
											aria-label="Notifications"
											className="divide-y divide-border"
										>
											{rows.map((notification) => (
												<li key={notification.id}>
													<NotificationItem notification={notification} />
												</li>
											))}
										</ol>
									</div>
								)
							}
						</PagedQuery>
					</section>
				</TabsContent>
			</Tabs>
		</div>
	);
}
