import type { JSX, ReactNode } from "react";
import { Label } from "../../components/ui/label";

export function FormField({
	id,
	label,
	required = false,
	description,
	error,
	children,
}: {
	id: string;
	label: string;
	required?: boolean;
	description?: string | undefined;
	error?: string | undefined;
	children: ReactNode;
}): JSX.Element {
	return (
		<div className="space-y-1.5">
			<Label htmlFor={id}>
				{label}
				{required && (
					<span className="text-destructive" aria-hidden="true">
						*
					</span>
				)}
			</Label>
			{children}
			{description && (
				<p id={`${id}-description`} className="text-xs text-muted-foreground">
					{description}
				</p>
			)}
			{error && (
				<p id={`${id}-error`} className="text-xs font-medium text-destructive">
					{error}
				</p>
			)}
		</div>
	);
}
