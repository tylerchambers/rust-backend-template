import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export function Table({
	className,
	narrowLayout = "table",
	...props
}: ComponentProps<"table"> & {
	narrowLayout?: "table" | "stacked";
}): JSX.Element {
	return (
		<div
			data-slot="table-container"
			className="collection-surface @container/table-frame relative w-full overflow-x-auto"
		>
			<table
				data-slot="table"
				data-narrow-layout={narrowLayout}
				role={narrowLayout === "stacked" ? "table" : undefined}
				className={cn("w-full caption-bottom text-sm", className)}
				{...props}
			/>
		</div>
	);
}

export function TableHeader({
	className,
	...props
}: ComponentProps<"thead">): JSX.Element {
	return (
		<thead
			data-slot="table-header"
			className={cn("bg-muted text-secondary-foreground", className)}
			{...props}
		/>
	);
}

export function TableBody({
	className,
	...props
}: ComponentProps<"tbody">): JSX.Element {
	return (
		<tbody
			data-slot="table-body"
			className={cn("collection-rows", className)}
			{...props}
		/>
	);
}

export function TableRow({
	className,
	...props
}: ComponentProps<"tr">): JSX.Element {
	return (
		<tr
			data-slot="table-row"
			className={cn("in-[thead]:border-b", className)}
			{...props}
		/>
	);
}

export function TableHead({
	className,
	...props
}: ComponentProps<"th">): JSX.Element {
	return (
		<th
			data-slot="table-head"
			className={cn(
				"h-9 whitespace-nowrap px-2 py-2 text-left align-middle text-sm font-semibold sm:px-3",
				className,
			)}
			{...props}
		/>
	);
}

export function TableCell({
	className,
	mobileLabel,
	children,
	variant = "default",
	...props
}: ComponentProps<"td"> & {
	mobileLabel?: string;
	variant?: "default" | "empty" | "actions";
}): JSX.Element {
	return (
		<td
			data-slot="table-cell"
			data-variant={variant}
			className={cn(
				variant === "empty"
					? "collection-empty"
					: "px-2 py-2 align-middle sm:px-3",
				variant === "actions" && "w-px whitespace-nowrap text-right",
				className,
			)}
			{...props}
		>
			{mobileLabel && (
				<span
					data-slot="table-field-label"
					className="hidden"
					aria-hidden="true"
				>
					{mobileLabel}
				</span>
			)}
			{children}
		</td>
	);
}
