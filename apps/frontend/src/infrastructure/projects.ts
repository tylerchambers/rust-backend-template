import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import type { BackendClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { workspaceName } from "../domain/workspace";
import { writeHeaders } from "./browser";
import { nextIdCursor, workspacePageSize } from "./workspacePage";
import { workspaceBody } from "./workspaceResponse";

const projectSchema = z
	.object({
		id: z.uuid(),
		organization_id: z.uuid(),
		name: workspaceName,
		version: z.int().positive(),
		archived: z.boolean(),
	})
	.transform(({ organization_id, ...project }) => ({
		...project,
		organizationId: organization_id,
	}));
export type Project = z.output<typeof projectSchema>;

function scopedProject(organizationId: string, projectId?: string) {
	return projectSchema.refine(
		(project) =>
			project.organizationId === organizationId &&
			(projectId === undefined || project.id === projectId),
	);
}

export function projectListKey(organizationId: string) {
	return ["workspace", "projects", organizationId] as const;
}

export function projectSearchPrefix(organizationId: string) {
	return [...projectListKey(organizationId), "search"] as const;
}

export function organizationProjectDetailPrefix(organizationId: string) {
	return ["workspace", "project", organizationId] as const;
}

export function projectDetailKey(organizationId: string, projectId: string) {
	return [
		...organizationProjectDetailPrefix(organizationId),
		projectId,
	] as const;
}

export function projectList(
	client: BackendClient,
	organizationId: string,
	prefix = "",
) {
	const pageSchema = z
		.array(scopedProject(organizationId))
		.max(workspacePageSize);
	return infiniteQueryOptions({
		queryKey: prefix
			? ([...projectSearchPrefix(organizationId), prefix] as const)
			: projectListKey(organizationId),
		initialPageParam: "",
		gcTime: 0,
		queryFn: async ({ pageParam, signal }) =>
			pageSchema.parse(
				workspaceBody(
					await client.GET("/v1/organizations/{organization}/projects", {
						params: {
							path: { organization: organizationId },
							query: {
								...(pageParam && { after: pageParam }),
								...(prefix && { q: prefix }),
							},
						},
						signal,
						cache: "no-store",
						redirect: "error",
					}),
				),
			),
		getNextPageParam: (page) => nextIdCursor(page),
	});
}

export function projectDetail(
	client: BackendClient,
	organizationId: string,
	projectId: string,
) {
	return queryOptions({
		queryKey: projectDetailKey(organizationId, projectId),
		gcTime: 0,
		queryFn: async ({ signal }) =>
			fetchProjectDetail(client, organizationId, projectId, signal),
	});
}

export function projectConflictDetail(
	client: BackendClient,
	organizationId: string,
	projectId: string,
	conflictVersion: number,
) {
	return queryOptions({
		queryKey: [
			...projectDetailKey(organizationId, projectId),
			"conflict",
			conflictVersion,
		] as const,
		gcTime: 0,
		staleTime: 0,
		queryFn: async ({ signal }) =>
			fetchProjectDetail(client, organizationId, projectId, signal),
	});
}

async function fetchProjectDetail(
	client: BackendClient,
	organizationId: string,
	projectId: string,
	signal: AbortSignal,
): Promise<Project> {
	return scopedProject(organizationId, projectId).parse(
		workspaceBody(
			await client.GET("/v1/organizations/{organization}/projects/{project}", {
				params: {
					path: { organization: organizationId, project: projectId },
				},
				signal,
				cache: "no-store",
				redirect: "error",
			}),
		),
	);
}

export async function createProject(
	client: BackendClient,
	organizationId: string,
	name: string,
): Promise<Project> {
	const result = await client.POST(
		"/v1/organizations/{organization}/projects",
		{
			params: {
				path: { organization: organizationId },
				header: writeHeaders(),
			},
			body: { name },
			redirect: "error",
		},
	);
	return scopedProject(organizationId).parse(workspaceBody(result));
}

export async function renameProject(
	client: BackendClient,
	project: Pick<Project, "organizationId" | "id" | "version">,
	name: string,
): Promise<Project> {
	const result = await client.PATCH(
		"/v1/organizations/{organization}/projects/{project}",
		{
			params: {
				path: { organization: project.organizationId, project: project.id },
				header: writeHeaders(),
			},
			body: { name, version: project.version },
			redirect: "error",
		},
	);
	return scopedProject(project.organizationId, project.id).parse(
		workspaceBody(result),
	);
}

export async function setProjectArchived(
	client: BackendClient,
	project: Project,
	archived: boolean,
	header = writeHeaders(),
): Promise<Project> {
	const result = await client.PATCH(
		"/v1/organizations/{organization}/projects/{project}/status",
		{
			params: {
				path: { organization: project.organizationId, project: project.id },
				header,
			},
			body: { archived, version: project.version },
			redirect: "error",
		},
	);
	return scopedProject(project.organizationId, project.id).parse(
		workspaceBody(result),
	);
}

export async function deleteProject(
	client: BackendClient,
	project: Project,
	header = writeHeaders(),
): Promise<void> {
	const result = await client.DELETE(
		"/v1/organizations/{organization}/projects/{project}",
		{
			params: {
				path: { organization: project.organizationId, project: project.id },
				query: { version: project.version },
				header,
			},
			redirect: "error",
		},
	);
	workspaceBody(result);
}
