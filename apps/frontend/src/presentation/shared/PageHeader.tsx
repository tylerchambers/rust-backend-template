import { createLink } from "@tanstack/react-router";
import { Settings } from "lucide-react";
import { type ComponentProps, type JSX, type ReactNode, useId } from "react";
import { Button } from "../../components/ui/button";
import { CollectionToolbar } from "../../components/ui/collection";
import {
	Tooltip,
	TooltipContent,
	TooltipProvider,
	TooltipTrigger,
} from "../../components/ui/tooltip";

export const SettingsLink = createLink(function SettingsAnchor({
	label,
	href,
	...anchorProps
}: ComponentProps<"a"> & { label: string }) {
	return (
		<TooltipProvider>
			<Tooltip>
				<TooltipTrigger asChild>
					<Button
						asChild
						variant="ghost"
						size="icon-sm"
						className="text-muted-foreground"
					>
						<a href={href} {...anchorProps} aria-label={label}>
							<Settings aria-hidden="true" />
						</a>
					</Button>
				</TooltipTrigger>
				<TooltipContent>{label}</TooltipContent>
			</Tooltip>
		</TooltipProvider>
	);
});

export function PageHeader({
	title,
	titleAction,
	description,
	actions,
}: {
	title: string;
	titleAction?: ReactNode;
	description?: string;
	actions?: ReactNode;
}): JSX.Element {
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

export function SettingsSection({
	title,
	children,
}: {
	title: string;
	children: ReactNode;
}): JSX.Element {
	const id = useId();
	return (
		<section aria-labelledby={id} className="space-y-4">
			<SectionHeader id={id} title={title} />
			{children}
		</section>
	);
}
