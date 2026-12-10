import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import type { CustomerClient } from "rust-backend-template-sdk";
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
	client: CustomerClient,
	organizationId: string,
	query = "",
	archived = false,
) {
	const pageSchema = z
		.array(scopedProject(organizationId).refine((p) => p.archived === archived))
		.max(workspacePageSize);
	return infiniteQueryOptions({
		queryKey: query
			? ([...projectSearchPrefix(organizationId), archived, query] as const)
			: archived
				? ([...projectListKey(organizationId), "archived"] as const)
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
								...(query && { q: query }),
								...(archived && { archived }),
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
	client: CustomerClient,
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
	client: CustomerClient,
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
	client: CustomerClient,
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
	client: CustomerClient,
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
	client: CustomerClient,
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
	client: CustomerClient,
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
