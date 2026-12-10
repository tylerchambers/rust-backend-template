import { LoadingNotice, QueryErrorAlert } from "@repo/ui/components/feedback";
import {
	PageHeader,
	SettingsPage,
	SettingsSection,
} from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { type UseQueryResult, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowLeft } from "lucide-react";
import type { JSX } from "react";
import { z } from "zod";
import { useAccountSession } from "../../application/accountSession";
import { useBackend } from "../../application/backend";
import { organizationDetail } from "../../infrastructure/organizations";
import { type Project, projectDetail } from "../../infrastructure/projects";
import {
	isWorkspaceUnavailableToUser,
	workspaceError,
} from "../../infrastructure/workspaceResponse";
import { SettingsLink } from "../SettingsLink";
import { ProjectStatusBadge } from "../shared/StatusBadge";
import { WorkEntry } from "../WorkSso";
import { WorkspaceBreadcrumbs } from "../WorkspaceBreadcrumbs";
import { ProjectLifecycle } from "./ProjectLifecycle";
import { RenameProject } from "./RenameProject";

type ProjectParams = {
	organizationId: string;
	projectId: string;
	page?: "detail" | "settings";
};
const uuid = z.uuid();

function ProjectDetails({
	organizationId,
	projectId,
	page = "detail",
}: ProjectParams): JSX.Element {
	const backend = useBackend();
	const { account } = useAccountSession();
	const project = useQuery(projectDetail(backend, organizationId, projectId));
	const organization = useQuery(organizationDetail(backend, organizationId));
	const unavailable = isWorkspaceUnavailableToUser(project.error);
	const org =
		unavailable || isWorkspaceUnavailableToUser(organization.error)
			? undefined
			: organization.data;
	const projectName = unavailable
		? "Project"
		: (project.data?.name ?? "Project");

	return (
		<div className="space-y-6">
			{unavailable && (
				<WorkEntry
					organizationId={organizationId}
					email={account.email}
					requiredOnly
				/>
			)}
			<WorkspaceBreadcrumbs
				current={page === "settings" ? "Settings" : projectName}
				project={
					page === "settings" ? { id: projectId, name: projectName } : undefined
				}
				organizationId={organizationId}
				organizationName={org?.name}
			/>
			<ProjectContent project={project} settings={page === "settings"} />
		</div>
	);
}

function ProjectContent({
	project,
	settings,
}: {
	project: UseQueryResult<Project>;
	settings: boolean;
}): JSX.Element {
	if (project.isPending) return <LoadingNotice text="Loading project…" />;
	if (project.isError) {
		return (
			<QueryErrorAlert
				title="Could not load project"
				message={workspaceError(project.error)}
				retrying={project.isFetching}
				onRetry={() => void project.refetch()}
			/>
		);
	}

	const record = project.data;
	if (settings) {
		return (
			<SettingsPage title={`${record.name} settings`}>
				<SettingsSection title="General">
					<RenameProject project={record} />
				</SettingsSection>
				<SettingsSection title="Project lifecycle">
					<ProjectLifecycle project={record} />
				</SettingsSection>
			</SettingsPage>
		);
	}
	return (
		<PageHeader
			title={record.name}
			titleAction={
				<>
					<SettingsLink
						to="/organizations/$organizationId/projects/$projectId/settings"
						params={{
							organizationId: record.organizationId,
							projectId: record.id,
						}}
						label="Project settings"
					/>
					<ProjectStatusBadge archived={record.archived} />
				</>
			}
		/>
	);
}

export function ProjectPage({
	organizationId,
	projectId,
	page = "detail",
}: ProjectParams): JSX.Element {
	const org = uuid.safeParse(organizationId.toLowerCase());
	const id = uuid.safeParse(projectId.toLowerCase());
	if (org.success && id.success) {
		return (
			<ProjectDetails
				key={`${org.data}:${id.data}`}
				organizationId={org.data}
				projectId={id.data}
				page={page}
			/>
		);
	}
	return (
		<div className="space-y-6">
			<WorkspaceBreadcrumbs
				current="Invalid project link"
				organizationId={org.data}
			/>
			<PageHeader
				title="Invalid project link"
				description="The project identifier in this link is not valid."
			/>
			<Button asChild variant="outline">
				<Link to="/">
					<ArrowLeft aria-hidden="true" />
					Back to organizations
				</Link>
			</Button>
		</div>
	);
}
