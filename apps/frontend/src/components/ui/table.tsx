import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export function Table({
	className,
	...props
}: ComponentProps<"table">): JSX.Element {
	return (
		<div
			data-slot="table-container"
			className="relative w-full overflow-x-auto rounded-lg border bg-card"
		>
			<table
				data-slot="table"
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
			className={cn("bg-muted/60 [&_tr]:border-b", className)}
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
			className={cn("[&_tr:last-child]:border-0", className)}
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
			className={cn("border-b transition-colors hover:bg-muted/30", className)}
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
				"h-10 px-4 text-left align-middle text-xs font-medium uppercase tracking-wide text-muted-foreground whitespace-nowrap",
				className,
			)}
			{...props}
		/>
	);
}

export function TableCell({
	className,
	...props
}: ComponentProps<"td">): JSX.Element {
	return (
		<td
			data-slot="table-cell"
			className={cn("px-4 py-3 align-middle", className)}
			{...props}
		/>
	);
}
