import { Label as LabelPrimitive } from "radix-ui";
import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export function Label({
	className,
	...props
}: ComponentProps<typeof LabelPrimitive.Root>): JSX.Element {
	return (
		<LabelPrimitive.Root
			data-slot="label"
			className={cn(
				"flex items-center gap-1 text-sm font-semibold leading-5 peer-disabled:cursor-not-allowed peer-disabled:text-muted-foreground",
				className,
			)}
			{...props}
		/>
	);
}
