import { Settings } from "lucide-react";
import type { ComponentProps, JSX } from "react";
import { Button } from "./ui/button";
import {
	Tooltip,
	TooltipContent,
	TooltipProvider,
	TooltipTrigger,
} from "./ui/tooltip";

export function SettingsAnchor({
	label,
	href,
	...anchorProps
}: ComponentProps<"a"> & { label: string }): JSX.Element {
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
}
