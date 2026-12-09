import { Dialog as DialogPrimitive } from "radix-ui";
import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export function Dialog({
	...props
}: ComponentProps<typeof DialogPrimitive.Root>): JSX.Element {
	return <DialogPrimitive.Root data-slot="dialog" {...props} />;
}

export function DialogPortal({
	...props
}: ComponentProps<typeof DialogPrimitive.Portal>): JSX.Element {
	return <DialogPrimitive.Portal data-slot="dialog-portal" {...props} />;
}

export function DialogOverlay({
	className,
	...props
}: ComponentProps<typeof DialogPrimitive.Overlay>): JSX.Element {
	return (
		<DialogPrimitive.Overlay
			data-slot="dialog-overlay"
			className={cn("fixed inset-0 z-50 bg-overlay", className)}
			{...props}
		/>
	);
}

export function DialogContent({
	className,
	overlayClassName,
	children,
	...props
}: ComponentProps<typeof DialogPrimitive.Content> & {
	overlayClassName?: string | undefined;
}): JSX.Element {
	return (
		<DialogPortal>
			<DialogOverlay className={cn(overlayClassName)} />
			<DialogPrimitive.Content
				data-slot="dialog-content"
				className={cn(
					"fixed top-1/2 left-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[calc(100%-2rem)] max-w-md -translate-x-1/2 -translate-y-1/2 gap-4 overflow-y-auto rounded-md border bg-card p-4 text-card-foreground shadow-md",
					className,
				)}
				{...props}
			>
				{children}
			</DialogPrimitive.Content>
		</DialogPortal>
	);
}

export function DialogHeader({
	className,
	...props
}: ComponentProps<"div">): JSX.Element {
	return (
		<div
			data-slot="dialog-header"
			className={cn("flex flex-col gap-1 text-left", className)}
			{...props}
		/>
	);
}

export function DialogFooter({
	className,
	...props
}: ComponentProps<"div">): JSX.Element {
	return (
		<div
			data-slot="dialog-footer"
			className={cn(
				"flex flex-col gap-2 border-t pt-4 sm:flex-row sm:justify-end",
				className,
			)}
			{...props}
		/>
	);
}

export function DialogTitle({
	className,
	...props
}: ComponentProps<typeof DialogPrimitive.Title>): JSX.Element {
	return (
		<DialogPrimitive.Title
			data-slot="dialog-title"
			className={cn("text-lg font-semibold leading-snug", className)}
			{...props}
		/>
	);
}

export function DialogDescription({
	className,
	...props
}: ComponentProps<typeof DialogPrimitive.Description>): JSX.Element {
	return (
		<DialogPrimitive.Description
			data-slot="dialog-description"
			className={cn("text-sm text-muted-foreground", className)}
			{...props}
		/>
	);
}
