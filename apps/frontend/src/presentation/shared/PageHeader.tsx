import type { JSX, ReactNode } from "react";

export function PageHeader({
	title,
	badge,
	description,
	actions,
}: {
	title: string;
	badge?: ReactNode;
	description?: string;
	actions?: ReactNode;
}): JSX.Element {
	return (
		<div className="flex flex-wrap items-center justify-between gap-3">
			<div className="min-w-0 space-y-1">
				<div className="flex flex-wrap items-center gap-2">
					<h1 className="text-2xl font-semibold tracking-tight text-foreground">
						{title}
					</h1>
					{badge}
				</div>
				{description && (
					<p className="text-sm text-muted-foreground">{description}</p>
				)}
			</div>
			{actions && (
				<div className="flex flex-wrap items-center gap-2">{actions}</div>
			)}
		</div>
	);
}

export function SectionHeader({
	id,
	title,
	description,
	actions,
}: {
	id?: string;
	title: string;
	description?: string;
	actions?: ReactNode;
}): JSX.Element {
	return (
		<div className="flex flex-wrap items-center justify-between gap-3">
			<div className="min-w-0 space-y-0.5">
				<h2
					id={id}
					className="text-base font-semibold tracking-tight text-foreground"
				>
					{title}
				</h2>
				{description && (
					<p className="text-sm text-muted-foreground">{description}</p>
				)}
			</div>
			{actions && (
				<div className="flex flex-wrap items-center gap-2">{actions}</div>
			)}
		</div>
	);
}
