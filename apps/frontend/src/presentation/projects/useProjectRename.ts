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
	| { kind: "ready"; name: string; version: number; accept: () => void };

type ProjectRename = {
	base: Pick<Project, "name" | "version">;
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
	onSaved: (name: string) => void,
	onCancel: () => void,
): ProjectRename {
	const client = useBackend();
	// List refetches must not replace the version against which this draft was made.
	const [base, setBase] = useState(project);
	const [name, setDraftName] = useState(project.name);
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
	const conflict = conflictState();
	const canSave = !conflict && parsed.success && name !== base.name;

	function setName(next: string): void {
		setDraftName(next);
		if (!hasConflict && rename.isError) rename.reset();
	}

	function conflictState(): Conflict | null {
		if (project.archived) return { kind: "archived" };
		if (!hasConflict) return null;
		if (latest.isFetching) return { kind: "pending", fetching: true };
		if (latest.isError) {
			return {
				kind: "failed",
				message: workspaceError(latest.error),
				retry: () => void latest.refetch(),
			};
		}
		const current = latest.data;
		if (!current) return { kind: "pending", fetching: false };
		if (current.archived) return { kind: "archived" };
		return {
			kind: "ready",
			name: current.name,
			version: current.version,
			accept: () => {
				setBase(current);
				sync(current);
				rename.reset();
			},
		};
	}

	return {
		base,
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
					onSuccess: (updated) => onSaved(updated.name),
				});
			}
		},
		cancel: () => {
			if (hasConflict && latest.isSuccess && !latest.isFetching)
				sync(latest.data);
			onCancel();
		},
	};
}
