import { Check } from "lucide-react";
import type { JSX } from "react";
import { useDismissNotification } from "../../application/notifications";
import { Badge } from "../../components/ui/badge";
import { Button } from "../../components/ui/button";
import {
	Tooltip,
	TooltipContent,
	TooltipProvider,
	TooltipTrigger,
} from "../../components/ui/tooltip";
import type { Notification } from "../../infrastructure/notifications";
import { workspaceError } from "../../infrastructure/workspaceResponse";
import { cn } from "../../lib/utils";

function notificationTitle(notification: Notification): string {
	switch (notification.kind) {
		case "project.created":
			return `New project: ${notification.payload.projectName}`;
		case "invitation.accepted":
			return `${notification.payload.inviteeEmail} accepted your invitation`;
		default:
			return "Notification";
	}
}

export function NotificationItem({
	notification,
	compact = false,
}: {
	notification: Notification;
	compact?: boolean;
}): JSX.Element {
	const dismissal = useDismissNotification();
	const title = notificationTitle(notification);
	const role =
		notification.kind === "invitation.accepted"
			? notification.payload.isAdmin
				? "Admin"
				: "Member"
			: null;
	const dismissed = notification.state === "dismissed";

	return (
		<div
			className={cn(
				"relative flex items-start gap-3 py-3.5 pl-4 pr-12",
				compact && "py-3 pl-3 pr-12",
			)}
		>
			<div className="min-w-0 flex-1 space-y-1.5">
				<div className="flex flex-wrap items-center gap-2">
					<p className="text-sm font-medium leading-5 text-foreground">
						{title}
					</p>
					{dismissed && <Badge variant="outline">Dismissed</Badge>}
				</div>
				{dismissal.isError && (
					<p role="alert" className="text-xs text-destructive">
						Could not dismiss this notification:{" "}
						{workspaceError(dismissal.error)}
					</p>
				)}
				<div className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted-foreground">
					<span>
						{notification.organizationName ?? "Organization unavailable"}
					</span>
					{role && <span>{role}</span>}
					<time dateTime={notification.occurredAt} className="tabular-nums">
						{new Date(notification.occurredAt).toLocaleString()}
					</time>
				</div>
			</div>
			{!dismissed && (
				<div className="absolute inset-y-0 right-2 flex">
					<TooltipProvider delayDuration={200}>
						<Tooltip>
							<TooltipTrigger asChild>
								<Button
									variant="ghost"
									size="icon"
									className="h-full min-h-9 shrink-0 text-muted-foreground"
									aria-label={`Dismiss notification: ${title}`}
									disabled={dismissal.isPending}
									onClick={() => dismissal.mutate(notification.id)}
								>
									<Check className="size-5" aria-hidden="true" />
								</Button>
							</TooltipTrigger>
							<TooltipContent>Dismiss</TooltipContent>
						</Tooltip>
					</TooltipProvider>
				</div>
			)}
		</div>
	);
}
