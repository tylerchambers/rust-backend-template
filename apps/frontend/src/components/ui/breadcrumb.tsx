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
				"flex flex-wrap items-center gap-1.5 break-words text-sm text-muted-foreground sm:gap-2",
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
			className={cn("inline-flex max-w-full items-center gap-1.5", className)}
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
				"inline-flex items-center gap-1.5 rounded-sm transition-colors hover:text-foreground",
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
			className={cn("text-muted-foreground/60 [&>svg]:size-3.5", className)}
			{...props}
		>
			{children ?? <ChevronRight aria-hidden="true" />}
		</li>
	);
}
