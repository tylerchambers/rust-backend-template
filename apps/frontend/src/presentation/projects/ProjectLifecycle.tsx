import { Button } from "@repo/ui/components/ui/button";
import { type JSX, type RefObject, useState } from "react";
import { useProjectChange } from "../../application/projectLifecycle";
import type { Project } from "../../infrastructure/projects";
import { ConfirmAction } from "../ConfirmAction";

export function ProjectLifecycle({
	project,
	fallbackFocusRef,
}: {
	project: Project;
	fallbackFocusRef?: RefObject<HTMLElement | null>;
}): JSX.Element {
	const change = useProjectChange();
	const [reviewed, setReviewed] = useState<Project | null>(null);

	return (
		<>
			<Button
				variant={project.archived ? "outline" : "destructiveOutline"}
				onClick={() => setReviewed(project)}
			>
				{project.archived ? "Restore project" : "Archive project"}
			</Button>
			{reviewed && (
				<ConfirmAction
					destructive={!reviewed.archived}
					label={reviewed.archived ? "Restore project" : "Archive project"}
					description={
						reviewed.archived
							? `Restore ${reviewed.name} to active projects?`
							: `Archive ${reviewed.name}?`
					}
					submit={() => change(reviewed, !reviewed.archived)}
					onCancel={() => setReviewed(null)}
					onSuccess={() => setReviewed(null)}
					{...(fallbackFocusRef && { fallbackFocusRef })}
				/>
			)}
		</>
	);
}
