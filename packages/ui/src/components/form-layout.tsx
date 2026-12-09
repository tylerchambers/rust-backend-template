import type { ComponentProps, JSX } from "react";
import { cn } from "../lib/utils";

export function StackedForm({
	compact = false,
	className,
	...props
}: ComponentProps<"form"> & { compact?: boolean }): JSX.Element {
	return (
		<form
			className={cn("max-w-lg", compact ? "space-y-3" : "space-y-4", className)}
			{...props}
		/>
	);
}

export function FormActions({
	className,
	...props
}: ComponentProps<"div">): JSX.Element {
	return (
		<div
			className={cn("flex flex-wrap items-center gap-2", className)}
			{...props}
		/>
	);
}
