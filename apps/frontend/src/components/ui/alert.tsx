import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

const alertVariants = cva(
	"relative grid w-full grid-cols-[0_1fr] items-start gap-y-1 rounded-lg border px-4 py-3 text-sm has-[>svg]:grid-cols-[calc(var(--spacing)*4)_1fr] has-[>svg]:gap-x-3 [&>svg]:size-4 [&>svg]:translate-y-0.5 [&>svg]:text-current",
	{
		variants: {
			variant: {
				default: "border-border bg-card text-card-foreground",
				destructive:
					"border-destructive-border bg-destructive-subtle text-destructive [&_[data-slot=alert-description]]:text-foreground",
				warning:
					"border-warning-border bg-warning-subtle text-warning [&_[data-slot=alert-description]]:text-foreground",
				success:
					"border-success-border bg-success-subtle text-success [&_[data-slot=alert-description]]:text-foreground",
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
			className={cn(
				"col-start-2 font-medium leading-snug tracking-tight",
				className,
			)}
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
				"col-start-2 grid justify-items-start gap-2 text-sm leading-relaxed text-muted-foreground",
				className,
			)}
			{...props}
		/>
	);
}
