import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export function Input({
	className,
	type,
	...props
}: ComponentProps<"input">): JSX.Element {
	return (
		<input
			type={type}
			data-slot="input"
			className={cn(
				"flex h-control w-full min-w-0 rounded-md border border-input bg-card px-3 py-1 text-sm text-foreground placeholder:text-muted-foreground focus-visible:border-ring disabled:cursor-not-allowed disabled:bg-muted disabled:text-secondary-foreground aria-invalid:border-destructive pointer-coarse:text-base",
				className,
			)}
			{...props}
		/>
	);
}
