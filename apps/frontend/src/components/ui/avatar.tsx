import { Avatar as AvatarPrimitive } from "radix-ui";
import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export function Avatar({
	className,
	...props
}: ComponentProps<typeof AvatarPrimitive.Root>): JSX.Element {
	return (
		<AvatarPrimitive.Root
			data-slot="avatar"
			className={cn(
				"relative flex size-7 shrink-0 overflow-hidden rounded-full",
				className,
			)}
			{...props}
		/>
	);
}

export function AvatarFallback({
	className,
	...props
}: ComponentProps<typeof AvatarPrimitive.Fallback>): JSX.Element {
	return (
		<AvatarPrimitive.Fallback
			data-slot="avatar-fallback"
			className={cn(
				"flex size-full items-center justify-center rounded-full border border-primary-border bg-primary-subtle text-xs font-semibold text-primary",
				className,
			)}
			{...props}
		/>
	);
}
