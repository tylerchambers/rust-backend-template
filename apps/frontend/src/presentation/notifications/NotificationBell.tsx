import { LoadingNotice, QueryErrorAlert } from "@repo/ui/components/feedback";
import { Badge } from "@repo/ui/components/ui/badge";
import { Button } from "@repo/ui/components/ui/button";
import {
	Popover,
	PopoverContent,
	PopoverTrigger,
} from "@repo/ui/components/ui/popover";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Bell } from "lucide-react";
import { type JSX, useRef, useState } from "react";
import { useAccountSession } from "../../application/accountSession";
import { useBackend } from "../../application/backend";
import {
	activeNotificationCount,
	notificationList,
} from "../../infrastructure/notifications";
import { workspaceError } from "../../infrastructure/workspaceResponse";
import { NotificationItem } from "./NotificationItem";

export function NotificationBell(): JSX.Element {
	const client = useBackend();
	const { account } = useAccountSession();
	const [open, setOpen] = useState(false);
	const viewAll = useRef<HTMLAnchorElement>(null);
	const count = useQuery(activeNotificationCount(client, account.email));
	const notifications = useInfiniteQuery({
		...notificationList(client, account.email, "active"),
		enabled: open,
	});
	const latest = notifications.data?.pages[0]?.slice(0, 5);
	const activeCount = count.isSuccess ? count.data : undefined;

	return (
		<Popover open={open} onOpenChange={setOpen}>
			<PopoverTrigger asChild>
				<Button
					variant="ghost"
					aria-label={
						activeCount === undefined
							? "Notifications"
							: `Notifications, ${activeCount} active`
					}
				>
					<Bell aria-hidden="true" />
					{activeCount !== undefined && (
						<Badge variant="secondary" className="tabular-nums">
							{activeCount > 99 ? "99+" : activeCount}
						</Badge>
					)}
				</Button>
			</PopoverTrigger>
			<PopoverContent
				aria-label="Notifications"
				align="end"
				collisionPadding={8}
				className="w-96 p-0"
			>
				<div className="border-b px-4 py-3">
					<h2>Notifications</h2>
				</div>
				<div aria-busy={notifications.isFetching}>
					{notifications.isPending && (
						<div className="px-4 py-2">
							<LoadingNotice text="Loading notifications…" />
						</div>
					)}
					{notifications.isError && (
						<div className="p-3">
							<QueryErrorAlert
								title="Could not load notifications"
								message={workspaceError(notifications.error)}
								retrying={notifications.isFetching}
								onRetry={() => void notifications.refetch()}
							/>
						</div>
					)}
					{latest &&
						!notifications.isError &&
						(latest.length === 0 ? (
							<p className="collection-empty">No active notifications.</p>
						) : (
							<ol aria-label="Recent notifications" className="collection-rows">
								{latest.map((notification) => (
									<li key={notification.id}>
										<NotificationItem
											notification={notification}
											dismissFocusFallback={viewAll}
											onNavigate={() => setOpen(false)}
										/>
									</li>
								))}
							</ol>
						))}
				</div>
				<div className="border-t p-2">
					<Button asChild variant="link" className="w-full">
						<Link
							ref={viewAll}
							to="/notifications"
							onClick={() => setOpen(false)}
						>
							View all notifications
						</Link>
					</Button>
				</div>
			</PopoverContent>
		</Popover>
	);
}
