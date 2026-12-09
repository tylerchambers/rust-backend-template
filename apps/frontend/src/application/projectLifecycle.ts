import {
	type InfiniteData,
	type QueryClient,
	useMutation,
	useQueryClient,
} from "@tanstack/react-query";
import { useCallback } from "react";
import type { CustomerClient } from "rust-backend-template-sdk";
import { notificationPrefix } from "../infrastructure/notifications";
import {
	createOrganization,
	organizationListKey,
} from "../infrastructure/organizations";
import {
	createProject,
	type Project,
	projectDetailKey,
	projectListKey,
	projectSearchPrefix,
	renameProject,
	setProjectArchived,
} from "../infrastructure/projects";
import {
	isVersionConflict,
	isWorkspaceUnavailableToUser,
} from "../infrastructure/workspaceResponse";
import { useBackend } from "./backend";

// Workspace lifecycle writes. Organization creation and every project mutation
// run through this module so presentation components never touch the cache.

type ProjectPages = InfiniteData<Project[], string>;
type ProjectIdentity = Pick<Project, "organizationId" | "id" | "version">;

/**
 * Merge a server-backed project into the detail and list caches, keeping any
 * newer cached version and refreshing indexed search results.
 */
export function applyProjectRecord(cache: QueryClient, updated: Project): void {
	cache.setQueryData<Project>(
		projectDetailKey(updated.organizationId, updated.id),
		(old) => (!old || old.version <= updated.version ? updated : old),
	);
	if (updated.archived) {
		void cache.invalidateQueries({
			queryKey: projectListKey(updated.organizationId),
		});
		return;
	}
	cache.setQueryData<ProjectPages>(
		projectListKey(updated.organizationId),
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

export async function applyProjectRename(
	client: CustomerClient,
	cache: QueryClient,
	project: ProjectIdentity,
	name: string,
): Promise<Project> {
	const updated = await renameProject(client, project, name);
	applyProjectRecord(cache, updated);
	return updated;
}

export async function applyProjectCreation(
	client: CustomerClient,
	cache: QueryClient,
	organizationId: string,
	name: string,
): Promise<Project> {
	const created = await createProject(client, organizationId, name);
	await Promise.all([
		cache.invalidateQueries({ queryKey: projectListKey(organizationId) }),
		cache.invalidateQueries({ queryKey: notificationPrefix }),
	]);
	return created;
}

export async function applyProjectChange(
	client: CustomerClient,
	cache: QueryClient,
	project: Project,
	archived: boolean,
): Promise<void> {
	const { organizationId } = project;
	const detailKey = projectDetailKey(organizationId, project.id);
	try {
		const updated = await setProjectArchived(client, project, archived);
		await cache.cancelQueries({ queryKey: detailKey });
		cache.setQueryData<Project>(detailKey, (old) =>
			!old || old.version <= updated.version ? updated : old,
		);
		await cache.invalidateQueries({ queryKey: projectListKey(organizationId) });
	} catch (error) {
		if (isVersionConflict(error) || isWorkspaceUnavailableToUser(error)) {
			void cache.invalidateQueries({ queryKey: detailKey });
			void cache.invalidateQueries({
				queryKey: projectListKey(organizationId),
			});
		}
		throw error;
	}
}

export async function applyOrganizationCreation(
	client: CustomerClient,
	cache: QueryClient,
	name: string,
): Promise<string> {
	const id = await createOrganization(client, name);
	await cache.invalidateQueries({ queryKey: organizationListKey });
	return id;
}

export function useProjectCreation(organizationId: string) {
	const client = useBackend();
	const cache = useQueryClient();
	return useMutation({
		mutationFn: (name: string) =>
			applyProjectCreation(client, cache, organizationId, name),
	});
}

export function useOrganizationCreation() {
	const client = useBackend();
	const cache = useQueryClient();
	return useMutation({
		mutationFn: (name: string) =>
			applyOrganizationCreation(client, cache, name),
	});
}

export function useProjectChange() {
	const client = useBackend();
	const cache = useQueryClient();
	return (project: Project, archived: boolean): Promise<void> =>
		applyProjectChange(client, cache, project, archived);
}

export function useRenameProject(project: ProjectIdentity) {
	const client = useBackend();
	const cache = useQueryClient();
	const mutation = useMutation({
		mutationFn: (name: string) =>
			applyProjectRename(client, cache, project, name),
	});
	const sync = useCallback(
		(updated: Project) => applyProjectRecord(cache, updated),
		[cache],
	);
	const refreshDetail = useCallback(
		(organizationId: string, projectId: string) => {
			void cache.invalidateQueries({
				queryKey: projectDetailKey(organizationId, projectId),
				exact: true,
			});
		},
		[cache],
	);
	return { mutation, sync, refreshDetail };
}
