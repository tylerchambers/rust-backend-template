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
	sideOffset = 4,
	...props
}: ComponentProps<typeof PopoverPrimitive.Content>): JSX.Element {
	return (
		<PopoverPrimitive.Portal>
			<PopoverPrimitive.Content
				data-slot="popover-content"
				sideOffset={sideOffset}
				className={cn(
					"z-50 max-h-(--radix-popover-content-available-height) w-72 max-w-[calc(100vw-1rem)] overflow-y-auto rounded-md border bg-popover p-3 text-popover-foreground shadow-sm",
					className,
				)}
				{...props}
			/>
		</PopoverPrimitive.Portal>
	);
}
