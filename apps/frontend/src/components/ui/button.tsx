import { cva, type VariantProps } from "class-variance-authority";
import { Slot } from "radix-ui";
import type { ComponentProps, JSX } from "react";
import { cn } from "../../lib/utils";

export const buttonVariants = cva(
	"inline-flex shrink-0 cursor-pointer items-center justify-center gap-2 whitespace-nowrap rounded-md border border-transparent text-sm font-medium disabled:pointer-events-none disabled:opacity-50 pointer-coarse:min-h-11 pointer-coarse:min-w-11 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4 aria-invalid:border-destructive",
	{
		variants: {
			variant: {
				default:
					"bg-primary text-primary-foreground hover:bg-primary-hover active:bg-primary-active",
				destructive:
					"bg-destructive text-destructive-foreground hover:bg-destructive-hover active:bg-destructive-active",
				destructiveOutline:
					"border-destructive text-destructive-hover hover:bg-destructive-subtle hover:text-destructive-text active:border-destructive-active",
				outline:
					"border-input bg-card text-foreground hover:bg-secondary active:bg-border",
				secondary:
					"border-input bg-secondary text-secondary-foreground hover:bg-border active:border-secondary-foreground",
				ghost: "text-foreground hover:bg-secondary active:bg-border",
				destructiveGhost:
					"text-destructive-hover hover:bg-destructive-subtle hover:text-destructive-text active:border-destructive-border",
				link: "text-link",
			},
			size: {
				default: "h-control px-3",
				sm: "h-8 px-2 text-sm",
				lg: "h-10 px-4",
				icon: "size-9",
				"icon-sm": "size-8",
			},
		},
		defaultVariants: {
			variant: "default",
			size: "default",
		},
	},
);

export type ButtonProps = ComponentProps<"button"> &
	VariantProps<typeof buttonVariants> & {
		asChild?: boolean;
	};

export function Button({
	className,
	variant,
	size,
	asChild = false,
	type = "button",
	...props
}: ButtonProps): JSX.Element {
	if (asChild) {
		return (
			<Slot.Root
				data-slot="button"
				className={cn(buttonVariants({ variant, size, className }))}
				{...props}
			/>
		);
	}
	return (
		<button
			data-slot="button"
			type={type}
			className={cn(buttonVariants({ variant, size, className }))}
			{...props}
		/>
	);
}
