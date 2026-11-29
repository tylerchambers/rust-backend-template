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
				"flex flex-col gap-5 rounded-lg border bg-card py-5 text-card-foreground shadow-2xs",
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
			className={cn("flex flex-col gap-1.5 px-5", className)}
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
			className={cn("font-semibold leading-none tracking-tight", className)}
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
			className={cn("text-sm text-muted-foreground", className)}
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
			className={cn("px-5", className)}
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
			className={cn("flex flex-wrap items-center gap-2 px-5", className)}
			{...props}
		/>
	);
}
