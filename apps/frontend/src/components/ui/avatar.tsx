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
				"relative flex size-7 shrink-0 overflow-hidden rounded-md",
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
				"flex size-full items-center justify-center rounded-md border bg-secondary text-xs font-semibold text-secondary-foreground",
				className,
			)}
			{...props}
		/>
	);
}
