import { Popover as PopoverPrimitive } from "radix-ui";
import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export function Popover({
	...props
}: ComponentProps<typeof PopoverPrimitive.Root>): JSX.Element {
	return <PopoverPrimitive.Root data-slot="popover" {...props} />;
}

export function PopoverTrigger({
	...props
}: ComponentProps<typeof PopoverPrimitive.Trigger>): JSX.Element {
	return <PopoverPrimitive.Trigger data-slot="popover-trigger" {...props} />;
}

export function PopoverContent({
	className,
	sideOffset = 6,
	...props
}: ComponentProps<typeof PopoverPrimitive.Content>): JSX.Element {
	return (
		<PopoverPrimitive.Portal>
			<PopoverPrimitive.Content
				data-slot="popover-content"
				sideOffset={sideOffset}
				className={cn(
					"z-50 w-72 max-w-[calc(100vw-1rem)] origin-(--radix-popover-content-transform-origin) overflow-hidden rounded-md border bg-popover p-4 text-popover-foreground shadow-md outline-none data-[state=open]:animate-in data-[state=closed]:animate-out data-[state=closed]:fade-out-0 data-[state=open]:fade-in-0 data-[state=closed]:zoom-out-95 data-[state=open]:zoom-in-95",
					className,
				)}
				{...props}
			/>
		</PopoverPrimitive.Portal>
	);
}
