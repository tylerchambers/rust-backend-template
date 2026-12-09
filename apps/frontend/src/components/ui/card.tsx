import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export function Card({
	className,
	...props
}: ComponentProps<"div">): JSX.Element {
	return (
		<div
			data-slot="card"
			className={cn(
				"flex flex-col gap-4 rounded-md border bg-card py-4 text-card-foreground",
				className,
			)}
			{...props}
		/>
	);
}

export function CardHeader({
	className,
	...props
}: ComponentProps<"div">): JSX.Element {
	return (
		<div
			data-slot="card-header"
			className={cn("flex flex-col gap-1 border-b px-4 pb-4", className)}
			{...props}
		/>
	);
}

export function CardTitle({
	className,
	...props
}: ComponentProps<"div">): JSX.Element {
	return (
		<div
			data-slot="card-title"
			className={cn("text-lg font-semibold leading-snug", className)}
			{...props}
		/>
	);
}

export function CardDescription({
	className,
	...props
}: ComponentProps<"div">): JSX.Element {
	return (
		<div
			data-slot="card-description"
			className={cn("text-xs text-muted-foreground", className)}
			{...props}
		/>
	);
}

export function CardContent({
	className,
	...props
}: ComponentProps<"div">): JSX.Element {
	return (
		<div
			data-slot="card-content"
			className={cn("px-4", className)}
			{...props}
		/>
	);
}

export function CardFooter({
	className,
	...props
}: ComponentProps<"div">): JSX.Element {
	return (
		<div
			data-slot="card-footer"
			className={cn("flex flex-wrap items-center gap-2 px-4", className)}
			{...props}
		/>
	);
}
