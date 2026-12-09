import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useBackend } from "../../application/backend";
import { useRenameProject } from "../../application/projectLifecycle";
import { workspaceName } from "../../domain/workspace";
import {
	type Project,
	projectConflictDetail,
} from "../../infrastructure/projects";
import {
	isVersionConflict,
	isWorkspaceUnavailableToUser,
	workspaceError,
} from "../../infrastructure/workspaceResponse";

type Conflict =
	| { kind: "pending"; fetching: boolean }
	| { kind: "failed"; message: string; retry: () => void }
	| { kind: "archived" }
	| { kind: "ready"; name: string; accept: () => void };

type ProjectRename = {
	hasDraft: boolean;
	name: string;
	setName: (name: string) => void;
	nameError: string | undefined;
	canSave: boolean;
	isSaving: boolean;
	saveError: string | null;
	conflict: Conflict | null;
	save: () => void;
	cancel: () => void;
};

export function useProjectRename(
	project: Project,
	focusName: () => void,
): ProjectRename {
	const client = useBackend();
	// Follow the live record until the first edit, then guard that draft's write.
	const [draft, setDraft] = useState<{ base: Project; name: string } | null>(
		null,
	);
	const base = draft?.base ?? project;
	const name = draft?.name ?? project.name;
	const parsed = workspaceName.safeParse(name);
	const { mutation: rename, sync, refreshDetail } = useRenameProject(base);
	const hasConflict = isVersionConflict(rename.error);
	const latest = useQuery({
		...projectConflictDetail(
			client,
			project.organizationId,
			project.id,
			base.version,
		),
		enabled: hasConflict,
	});
	// A conflict read also updates the settings heading and lifecycle action.
	// The draft keeps its original base until the user explicitly accepts it.
	useEffect(() => {
		if (hasConflict && latest.data && latest.data.version > project.version) {
			sync(latest.data);
		}
	}, [hasConflict, latest.data, project.version, sync]);
	useEffect(() => {
		if (
			hasConflict &&
			latest.isError &&
			isWorkspaceUnavailableToUser(latest.error)
		) {
			refreshDetail(project.organizationId, project.id);
		}
	}, [
		hasConflict,
		latest.error,
		latest.isError,
		project.id,
		project.organizationId,
		refreshDetail,
	]);
	const current =
		hasConflict && latest.data && latest.data.version > project.version
			? latest.data
			: project;
	const conflict = conflictState();
	const canSave = draft !== null && !conflict && parsed.success;

	function setName(next: string): void {
		setDraft(
			!hasConflict && (next === base.name || next === project.name)
				? null
				: { base, name: next },
		);
		if (!hasConflict && rename.isError) rename.reset();
	}

	function conflictState(): Conflict | null {
		if (!draft) return null;
		if (current.archived) return { kind: "archived" };
		if (!hasConflict) return null;
		if (latest.isFetching) return { kind: "pending", fetching: true };
		if (latest.isError) {
			return {
				kind: "failed",
				message: workspaceError(latest.error),
				retry: () => void latest.refetch(),
			};
		}
		if (!latest.data) return { kind: "pending", fetching: false };
		return {
			kind: "ready",
			name: current.name,
			accept: () => {
				setDraft(name === current.name ? null : { base: current, name });
				rename.reset();
				focusName();
			},
		};
	}

	return {
		hasDraft: draft !== null,
		name,
		setName,
		nameError:
			name && !parsed.success ? parsed.error.issues[0]?.message : undefined,
		canSave,
		isSaving: rename.isPending,
		saveError:
			!conflict && rename.isError ? workspaceError(rename.error) : null,
		conflict,
		save: () => {
			if (canSave && !rename.isPending) {
				rename.mutate(parsed.data, {
					onSuccess: () => {
						setDraft(null);
						focusName();
					},
				});
			}
		},
		cancel: () => {
			if (hasConflict && (!latest.isSuccess || latest.isFetching)) {
				refreshDetail(project.organizationId, project.id);
			}
			rename.reset();
			setDraft(null);
			focusName();
		},
	};
}
