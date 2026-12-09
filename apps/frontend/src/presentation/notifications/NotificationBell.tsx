import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Bell } from "lucide-react";
import { type JSX, useState } from "react";
import { useBackend } from "../../application/backend";
import { Badge } from "../../components/ui/badge";
import { Button } from "../../components/ui/button";
import {
	Popover,
	PopoverContent,
	PopoverTrigger,
} from "../../components/ui/popover";
import {
	activeNotificationCount,
	notificationList,
} from "../../infrastructure/notifications";
import { workspaceError } from "../../infrastructure/workspaceResponse";
import { QueryErrorAlert, Spinner } from "../shared/Feedback";
import { NotificationItem } from "./NotificationItem";

export function NotificationBell(): JSX.Element {
	const client = useBackend();
	const [open, setOpen] = useState(false);
	const count = useQuery({
		...activeNotificationCount(client),
		gcTime: 0,
		refetchInterval: 30_000,
	});
	const notifications = useInfiniteQuery({
		...notificationList(client, "active"),
		enabled: open,
	});
	const latest = notifications.data?.pages[0]?.slice(0, 5);
	const activeCount = count.data ?? 0;

	return (
		<Popover open={open} onOpenChange={setOpen}>
			<PopoverTrigger asChild>
				<Button
					variant="ghost"
					size="icon"
					className="relative"
					aria-label={`Notifications, ${activeCount} active`}
				>
					<Bell aria-hidden="true" />
					<Badge
						variant="secondary"
						className="absolute -right-2 -top-2 min-w-5 rounded-full px-1 py-0 text-[10px] leading-4 tabular-nums"
					>
						{activeCount}
					</Badge>
				</Button>
			</PopoverTrigger>
			<PopoverContent align="end" className="w-96 p-0">
				<div className="border-b px-4 py-3">
					<h2 className="text-sm font-semibold">Notifications</h2>
				</div>
				<div aria-busy={notifications.isFetching}>
					{notifications.isPending && (
						<div
							role="status"
							className="flex items-center gap-2 p-4 text-sm text-muted-foreground"
						>
							<Spinner />
							Loading notifications…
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
							<p className="p-6 text-center text-sm text-muted-foreground">
								No active notifications.
							</p>
						) : (
							<ol
								aria-label="Recent notifications"
								className="divide-y divide-border"
							>
								{latest.map((notification) => (
									<li key={notification.id}>
										<NotificationItem notification={notification} compact />
									</li>
								))}
							</ol>
						))}
				</div>
				<div className="border-t p-2">
					<Button asChild variant="ghost" className="w-full">
						<Link to="/notifications" onClick={() => setOpen(false)}>
							View all notifications
						</Link>
					</Button>
				</div>
			</PopoverContent>
		</Popover>
	);
}
