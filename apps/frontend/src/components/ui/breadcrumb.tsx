import { ChevronRight } from "lucide-react";
import { Slot } from "radix-ui";
import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export function Breadcrumb({ ...props }: ComponentProps<"nav">): JSX.Element {
	return <nav aria-label="Breadcrumb" data-slot="breadcrumb" {...props} />;
}

export function BreadcrumbList({
	className,
	...props
}: ComponentProps<"ol">): JSX.Element {
	return (
		<ol
			data-slot="breadcrumb-list"
			className={cn(
				"flex flex-wrap items-center gap-x-2 gap-y-1 wrap-anywhere text-sm text-secondary-foreground",
				className,
			)}
			{...props}
		/>
	);
}

export function BreadcrumbItem({
	className,
	...props
}: ComponentProps<"li">): JSX.Element {
	return (
		<li
			data-slot="breadcrumb-item"
			className={cn("min-w-0 max-w-full", className)}
			{...props}
		/>
	);
}

export function BreadcrumbLink({
	asChild = false,
	className,
	...props
}: ComponentProps<"a"> & { asChild?: boolean }): JSX.Element {
	const Comp = asChild ? Slot.Root : "a";
	return (
		<Comp
			data-slot="breadcrumb-link"
			className={cn(
				"text-link inline-block max-w-full rounded-md pointer-coarse:py-3",
				className,
			)}
			{...props}
		/>
	);
}

export function BreadcrumbPage({
	className,
	...props
}: ComponentProps<"span">): JSX.Element {
	return (
		<span
			data-slot="breadcrumb-page"
			aria-current="page"
			className={cn("font-medium text-foreground", className)}
			{...props}
		/>
	);
}

export function BreadcrumbSeparator({
	children,
	className,
	...props
}: ComponentProps<"li">): JSX.Element {
	return (
		<li
			data-slot="breadcrumb-separator"
			role="presentation"
			aria-hidden="true"
			className={cn("text-secondary-foreground [&>svg]:size-3", className)}
			{...props}
		>
			{children ?? <ChevronRight aria-hidden="true" />}
		</li>
	);
}
