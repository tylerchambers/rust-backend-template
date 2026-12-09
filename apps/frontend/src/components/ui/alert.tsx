import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

const alertVariants = cva(
	"relative grid w-full grid-cols-[0_minmax(0,1fr)] items-start gap-y-1 rounded-md border px-3 py-2 text-sm has-[>svg]:grid-cols-[1rem_minmax(0,1fr)] has-[>svg]:gap-x-2 [&>svg]:size-4 [&>svg]:translate-y-0.5",
	{
		variants: {
			variant: {
				default: "border-border bg-card text-card-foreground",
				destructive:
					"border-destructive-border bg-destructive-subtle text-destructive-text",
				warning: "border-warning-border bg-warning-subtle text-warning-text",
				success: "border-success-border bg-success-subtle text-success-text",
				info: "border-info-border bg-info-subtle text-info-text",
			},
		},
		defaultVariants: {
			variant: "default",
		},
	},
);

export function Alert({
	className,
	variant,
	role = "alert",
	...props
}: ComponentProps<"div"> & VariantProps<typeof alertVariants>): JSX.Element {
	return (
		<div
			data-slot="alert"
			role={role}
			className={cn(alertVariants({ variant }), className)}
			{...props}
		/>
	);
}

export function AlertTitle({
	className,
	...props
}: ComponentProps<"div">): JSX.Element {
	return (
		<div
			data-slot="alert-title"
			className={cn("col-start-2 font-semibold leading-snug", className)}
			{...props}
		/>
	);
}

export function AlertDescription({
	className,
	...props
}: ComponentProps<"div">): JSX.Element {
	return (
		<div
			data-slot="alert-description"
			className={cn(
				"col-start-2 grid justify-items-start gap-2 text-sm",
				className,
			)}
			{...props}
		/>
	);
}
