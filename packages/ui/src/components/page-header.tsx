import { type ComponentProps, type JSX, type ReactNode, useId } from "react";
import { cn } from "../lib/utils";
import { CollectionToolbar } from "./collection";

type HeadingProps = {
	title: string;
	description?: string;
	actions?: ReactNode;
};

export function PageHeader({
	title,
	titleAction,
	description,
	actions,
}: HeadingProps & { titleAction?: ReactNode }): JSX.Element {
	return (
		<CollectionToolbar as="header" className="page-heading" controls={actions}>
			<div className="min-w-0 space-y-1">
				<div className="flex items-center gap-1">
					<h1 className="min-w-0">{title}</h1>
					{titleAction}
				</div>
				{description && (
					<p className="text-secondary-foreground">{description}</p>
				)}
			</div>
		</CollectionToolbar>
	);
}

export function PageSection({
	className,
	...props
}: ComponentProps<"section">): JSX.Element {
	return <section className={cn("space-y-4", className)} {...props} />;
}

export function SectionHeader({
	id,
	title,
	description,
	actions,
}: HeadingProps & { id?: string }): JSX.Element {
	return (
		<CollectionToolbar controls={actions}>
			<div className="min-w-0 space-y-1">
				<h2 id={id}>{title}</h2>
				{description && (
					<p className="text-secondary-foreground">{description}</p>
				)}
			</div>
		</CollectionToolbar>
	);
}

export function SettingsPage({
	children,
	...heading
}: HeadingProps & { children: ReactNode }): JSX.Element {
	return (
		<div className="settings-sections">
			<PageHeader {...heading} />
			{children}
		</div>
	);
}

export function SettingsSection({
	children,
	busy,
	className,
	...heading
}: HeadingProps & {
	children: ReactNode;
	busy?: boolean;
	className?: string;
}): JSX.Element {
	const id = useId();
	return (
		<PageSection aria-labelledby={id} aria-busy={busy} className={className}>
			<SectionHeader id={id} {...heading} />
			{children}
		</PageSection>
	);
}
