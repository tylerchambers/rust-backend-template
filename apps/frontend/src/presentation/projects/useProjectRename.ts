import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useBackend } from "../../application/backend";
import { workspaceName } from "../../domain/workspace";
import {
	type Project,
	projectConflictDetail,
	projectDetail,
	projectDetailKey,
	projectList,
	projectSearchPrefix,
	renameProject,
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
	const cache = useQueryClient();
	// List refetches must not replace the version against which this draft was made.
	const [base, setBase] = useState(project);
	const [name, setDraftName] = useState(project.name);
	const parsed = workspaceName.safeParse(name);
	const rename = useMutation({
		mutationFn: (newName: string) => renameProject(client, base, newName),
		networkMode: "always",
		retry: false,
		onSuccess: updateCache,
	});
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
			void cache.invalidateQueries({
				queryKey: projectDetailKey(project.organizationId, project.id),
				exact: true,
			});
		}
	}, [
		cache,
		hasConflict,
		latest.error,
		latest.isError,
		project.id,
		project.organizationId,
	]);
	const conflict = conflictState();
	const canSave = !conflict && parsed.success && name !== base.name;

	function setName(next: string): void {
		setDraftName(next);
		if (!hasConflict && rename.isError) rename.reset();
	}

	function updateCache(updated: Project): void {
		cache.setQueryData(
			projectDetail(client, updated.organizationId, updated.id).queryKey,
			(old) => (!old || old.version <= updated.version ? updated : old),
		);
		cache.setQueryData(
			projectList(client, project.organizationId).queryKey,
			(old) =>
				old && {
					...old,
					pages: old.pages.map((page) =>
						page.map((item) =>
							item.id === updated.id && item.version <= updated.version
								? updated
								: item,
						),
					),
				},
		);
		void cache.invalidateQueries({
			queryKey: projectSearchPrefix(updated.organizationId),
		});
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
				updateCache(current);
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
				updateCache(latest.data);
			onCancel();
		},
	};
}
