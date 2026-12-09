import { Tooltip as TooltipPrimitive } from "radix-ui";
import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export function TooltipProvider({
	delayDuration = 0,
	...props
}: ComponentProps<typeof TooltipPrimitive.Provider>): JSX.Element {
	return (
		<TooltipPrimitive.Provider
			data-slot="tooltip-provider"
			delayDuration={delayDuration}
			{...props}
		/>
	);
}

export function Tooltip({
	...props
}: ComponentProps<typeof TooltipPrimitive.Root>): JSX.Element {
	return <TooltipPrimitive.Root data-slot="tooltip" {...props} />;
}

export function TooltipTrigger({
	...props
}: ComponentProps<typeof TooltipPrimitive.Trigger>): JSX.Element {
	return <TooltipPrimitive.Trigger data-slot="tooltip-trigger" {...props} />;
}

export function TooltipContent({
	className,
	sideOffset = 4,
	...props
}: ComponentProps<typeof TooltipPrimitive.Content>): JSX.Element {
	return (
		<TooltipPrimitive.Portal>
			<TooltipPrimitive.Content
				data-slot="tooltip-content"
				sideOffset={sideOffset}
				className={cn(
					"z-50 max-w-[min(18rem,calc(100vw-1rem))] rounded-md bg-foreground px-2 py-1 text-xs leading-normal text-background",
					className,
				)}
				{...props}
			/>
		</TooltipPrimitive.Portal>
	);
}
