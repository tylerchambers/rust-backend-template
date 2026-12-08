import { useNavigate } from "@tanstack/react-router";
import { type JSX, useState } from "react";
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
	delete: {
		label: "Delete project",
		description: "Permanently delete this project? This cannot be undone.",
	},
} as const;
type Decision = { action: keyof typeof actions; reviewed: Project };

export function ProjectLifecycle({
	project,
	isAdmin,
}: {
	project: Project;
	isAdmin: boolean;
}): JSX.Element {
	const navigate = useNavigate();
	const change = useProjectChange();
	const [decision, setDecision] = useState<Decision | null>(null);
	const statusAction = project.archived ? "restore" : "archive";

	async function submit({ action, reviewed }: Decision): Promise<void> {
		await change(reviewed, {
			kind: action === "restore" ? "unarchive" : action,
		});
	}

	return (
		<div className="flex flex-wrap gap-2">
			<Button
				variant="outline"
				onClick={() => setDecision({ action: statusAction, reviewed: project })}
			>
				{actions[statusAction].label}
			</Button>
			{isAdmin && (
				<Button
					variant="destructive"
					onClick={() => setDecision({ action: "delete", reviewed: project })}
				>
					{actions.delete.label}
				</Button>
			)}
			{decision && (
				<ConfirmAction
					label={actions[decision.action].label}
					destructive={decision.action === "delete"}
					description={`${decision.reviewed.name} · Version ${decision.reviewed.version}. ${actions[decision.action].description}`}
					submit={() => submit(decision)}
					onCancel={() => setDecision(null)}
					onSuccess={() => {
						if (decision.action === "delete") {
							void navigate({
								to: "/organizations/$organizationId",
								params: { organizationId: decision.reviewed.organizationId },
								replace: true,
							});
						}
						setDecision(null);
					}}
				/>
			)}
		</div>
	);
}
