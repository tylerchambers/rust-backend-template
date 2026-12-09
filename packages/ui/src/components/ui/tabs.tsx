import { Tabs as TabsPrimitive } from "radix-ui";
import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export function Tabs({
	className,
	...props
}: ComponentProps<typeof TabsPrimitive.Root>): JSX.Element {
	return (
		<TabsPrimitive.Root
			data-slot="tabs"
			className={cn("flex min-w-0 flex-col gap-4", className)}
			{...props}
		/>
	);
}

export function TabsList({
	className,
	...props
}: ComponentProps<typeof TabsPrimitive.List>): JSX.Element {
	return (
		<TabsPrimitive.List
			data-slot="tabs-list"
			className={cn(
				"flex max-w-full flex-wrap items-end gap-x-1 border-b",
				className,
			)}
			{...props}
		/>
	);
}

export function TabsTrigger({
	className,
	...props
}: ComponentProps<typeof TabsPrimitive.Trigger>): JSX.Element {
	return (
		<TabsPrimitive.Trigger
			data-slot="tabs-trigger"
			className={cn(
				"-mb-px inline-flex min-h-control cursor-pointer items-center justify-center gap-2 whitespace-nowrap border-b-2 border-transparent px-3 text-sm text-secondary-foreground hover:text-primary-hover focus-visible:-outline-offset-2 disabled:pointer-events-none disabled:opacity-50 data-[state=active]:border-primary data-[state=active]:font-semibold data-[state=active]:text-primary-hover",
				className,
			)}
			{...props}
		/>
	);
}

export function TabsContent({
	className,
	...props
}: ComponentProps<typeof TabsPrimitive.Content>): JSX.Element {
	return (
		<TabsPrimitive.Content
			data-slot="tabs-content"
			className={cn("min-w-0 flex-1", className)}
			{...props}
		/>
	);
}
