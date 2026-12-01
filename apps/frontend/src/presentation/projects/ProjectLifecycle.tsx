import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { type JSX, useState } from "react";
import { useBackend } from "../../application/backend";
import { Button } from "../../components/ui/button";
import { auditEventsKey } from "../../infrastructure/audit";
import {
	deleteProject,
	type Project,
	projectDetail,
	projectListKey,
	setProjectArchived,
} from "../../infrastructure/projects";
import {
	isVersionConflict,
	isWorkspaceUnavailableToUser,
} from "../../infrastructure/workspaceResponse";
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
	const client = useBackend();
	const cache = useQueryClient();
	const navigate = useNavigate();
	const [decision, setDecision] = useState<Decision | null>(null);
	const statusAction = project.archived ? "restore" : "archive";

	async function submit({ action, reviewed }: Decision): Promise<void> {
		const org = reviewed.organizationId;
		const detail = projectDetail(client, org, reviewed.id).queryKey;
		try {
			if (action === "delete") {
				await deleteProject(client, reviewed);
				cache.removeQueries({ queryKey: projectListKey(org) });
				cache.removeQueries({ queryKey: detail });
			} else {
				const updated = await setProjectArchived(
					client,
					reviewed,
					action === "archive",
				);
				await cache.cancelQueries({ queryKey: detail });
				cache.setQueryData(detail, (old) =>
					!old || old.version <= updated.version ? updated : old,
				);
				void cache.invalidateQueries({ queryKey: projectListKey(org) });
			}
			void cache.invalidateQueries({ queryKey: auditEventsKey(org) });
		} catch (error) {
			if (isVersionConflict(error) || isWorkspaceUnavailableToUser(error)) {
				void cache.invalidateQueries({ queryKey: detail });
			}
			throw error;
		}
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
