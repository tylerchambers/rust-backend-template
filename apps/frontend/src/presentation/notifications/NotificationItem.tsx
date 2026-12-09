import { Button } from "@repo/ui/components/ui/button";
import {
	Tooltip,
	TooltipContent,
	TooltipProvider,
	TooltipTrigger,
} from "@repo/ui/components/ui/tooltip";
import { Link } from "@tanstack/react-router";
import { Check } from "lucide-react";
import { type JSX, type RefObject, useCallback } from "react";
import { useDismissNotification } from "../../application/notifications";
import { roleLabel } from "../../domain/workspace";
import type { Notification } from "../../infrastructure/notifications";
import { workspaceError } from "../../infrastructure/workspaceResponse";

function notificationTitle(notification: Notification): string {
	switch (notification.kind) {
		case "project.created":
			return `New project: ${notification.payload.projectName}`;
		case "invitation.received":
			return `${notification.payload.inviterName} invited you to ${notification.organizationName}`;
		case "invitation.accepted":
			return `${notification.payload.inviteeEmail} accepted your invitation`;
	}
}

export function NotificationSubject({
	notification,
	onNavigate,
}: {
	notification: Notification;
	onNavigate?: () => void;
}): JSX.Element | string {
	const title = notificationTitle(notification);
	if (
		notification.kind !== "invitation.received" ||
		notification.audience !== "mailbox"
	)
		return title;
	return (
		<Link to="/invites" onClick={onNavigate} className="text-link">
			{title}
		</Link>
	);
}

export function notificationRole(notification: Notification): string | null {
	return notification.kind === "invitation.accepted"
		? roleLabel(notification.payload.isAdmin)
		: null;
}

export function NotificationTime({
	notification,
}: {
	notification: Notification;
}): JSX.Element {
	return (
		<time dateTime={notification.occurredAt} className="tabular-nums">
			{new Date(notification.occurredAt).toLocaleString()}
		</time>
	);
}

export function DismissNotification({
	notification,
	fallback,
	iconOnly = false,
}: {
	notification: Notification;
	fallback: RefObject<HTMLElement | null>;
	iconOnly?: boolean;
}): JSX.Element {
	const dismissal = useDismissNotification();
	const dismissAction = useCallback(
		(button: HTMLButtonElement | null) => {
			if (!button) return;
			return () => {
				if (button !== button.ownerDocument.activeElement) return;
				const nextRow = button.closest("li, tr")?.nextElementSibling;
				const nextControl =
					nextRow?.querySelector<HTMLElement>("a[href], button");
				(nextControl ?? fallback.current)?.focus();
			};
		},
		[fallback],
	);

	const button = (
		<Button
			ref={dismissAction}
			variant="ghost"
			size={iconOnly ? "icon" : "sm"}
			className={
				iconOnly
					? "h-full min-h-9 aria-disabled:opacity-50"
					: "aria-disabled:opacity-50"
			}
			aria-label={`Dismiss notification: ${notificationTitle(notification)}`}
			aria-disabled={dismissal.isPending}
			onClick={() => {
				if (!dismissal.isPending) dismissal.mutate(notification.id);
			}}
		>
			{iconOnly ? <Check className="size-5" aria-hidden="true" /> : "Dismiss"}
		</Button>
	);
	return (
		<>
			{iconOnly ? (
				<TooltipProvider delayDuration={200}>
					<Tooltip>
						<TooltipTrigger asChild>{button}</TooltipTrigger>
						<TooltipContent>Dismiss</TooltipContent>
					</Tooltip>
				</TooltipProvider>
			) : (
				button
			)}
			{dismissal.isError && (
				<p
					role="alert"
					className="col-span-full max-w-48 whitespace-normal text-xs text-destructive-text"
				>
					Could not dismiss this notification: {workspaceError(dismissal.error)}
				</p>
			)}
		</>
	);
}

export function NotificationItem({
	notification,
	dismissFocusFallback,
	onNavigate,
}: {
	notification: Notification;
	dismissFocusFallback: RefObject<HTMLElement | null>;
	onNavigate: () => void;
}): JSX.Element {
	const role = notificationRole(notification);
	return (
		<div className="grid grid-cols-[minmax(0,1fr)_auto] gap-x-2 px-3">
			<div className="min-w-0 space-y-1 py-3">
				<p className="wrap-anywhere font-medium">
					<NotificationSubject
						notification={notification}
						onNavigate={onNavigate}
					/>
				</p>
				<div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
					<span>
						{notification.organizationName ?? "Organization unavailable"}
					</span>
					{role && <span>{role}</span>}
					<NotificationTime notification={notification} />
				</div>
			</div>
			<DismissNotification
				notification={notification}
				fallback={dismissFocusFallback}
				iconOnly
			/>
		</div>
	);
}
