import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

const badgeVariants = cva(
	"inline-flex w-fit shrink-0 items-center justify-center gap-1 whitespace-nowrap rounded-md border px-2 py-0.5 text-xs font-semibold",
	{
		variants: {
			variant: {
				default: "border-transparent bg-primary text-primary-foreground",
				primary: "border-primary-border bg-accent text-accent-foreground",
				secondary: "border-border bg-secondary text-secondary-foreground",
				outline: "border-border bg-card text-muted-foreground",
				destructive:
					"border-destructive-border bg-destructive-subtle text-destructive-text",
				success: "border-success-border bg-success-subtle text-success-text",
				warning: "border-warning-border bg-warning-subtle text-warning-text",
				info: "border-info-border bg-info-subtle text-info-text",
			},
		},
		defaultVariants: {
			variant: "default",
		},
	},
);

export function Badge({
	className,
	variant,
	...props
}: ComponentProps<"span"> & VariantProps<typeof badgeVariants>): JSX.Element {
	return (
		<span
			data-slot="badge"
			className={cn(badgeVariants({ variant }), className)}
			{...props}
		/>
	);
}
