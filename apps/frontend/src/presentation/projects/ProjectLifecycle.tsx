import { type JSX, type RefObject, useState } from "react";
import { useProjectChange } from "../../application/projectLifecycle";
import { Button } from "../../components/ui/button";
import type { Project } from "../../infrastructure/projects";
import { ConfirmAction } from "../ConfirmAction";

const actions = {
	archive: {
		label: "Archive project",
		description: "Archived projects cannot be renamed until restored.",
	},
	restore: {
		label: "Restore project",
		description: "This will make the project active again.",
	},
} as const;

export function ProjectLifecycle({
	project,
	fallbackFocusRef,
}: {
	project: Project;
	fallbackFocusRef?: RefObject<HTMLElement | null>;
}): JSX.Element {
	const change = useProjectChange();
	const [reviewed, setReviewed] = useState<Project | null>(null);
	const action = actions[project.archived ? "restore" : "archive"];
	const decision =
		reviewed && actions[reviewed.archived ? "restore" : "archive"];

	return (
		<div className="flex flex-wrap gap-2">
			<Button variant="outline" onClick={() => setReviewed(project)}>
				{action.label}
			</Button>
			{reviewed && decision && (
				<ConfirmAction
					label={decision.label}
					description={`${reviewed.name} · Version ${reviewed.version}. ${decision.description}`}
					submit={() => change(reviewed, !reviewed.archived)}
					onCancel={() => setReviewed(null)}
					onSuccess={() => setReviewed(null)}
					{...(fallbackFocusRef && { fallbackFocusRef })}
				/>
			)}
		</div>
	);
}
