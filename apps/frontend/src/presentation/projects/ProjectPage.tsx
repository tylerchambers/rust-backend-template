import { type UseQueryResult, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowLeft, Pencil } from "lucide-react";
import { type JSX, useEffect, useRef, useState } from "react";
import { z } from "zod";
import { useBackend } from "../../application/backend";
import { Button } from "../../components/ui/button";
import {
	Card,
	CardContent,
	CardDescription,
	CardHeader,
	CardTitle,
} from "../../components/ui/card";
import { organizationDetail } from "../../infrastructure/organizations";
import { type Project, projectDetail } from "../../infrastructure/projects";
import {
	isWorkspaceUnavailableToUser,
	workspaceError,
} from "../../infrastructure/workspaceResponse";
import { LoadingNotice, QueryErrorAlert } from "../shared/Feedback";
import { ProjectStatusBadge } from "../shared/StatusBadge";
import { WorkspaceBreadcrumbs } from "../WorkspaceBreadcrumbs";
import { ProjectLifecycle } from "./ProjectLifecycle";
import { RenameProject } from "./RenameProject";

type ProjectParams = { organizationId: string; projectId: string };
const uuid = z.uuid();

function ProjectDetails({
	organizationId,
	projectId,
}: ProjectParams): JSX.Element {
	const backend = useBackend();
	const project = useQuery(projectDetail(backend, organizationId, projectId));
	const organization = useQuery(organizationDetail(backend, organizationId));
	const unavailable = isWorkspaceUnavailableToUser(project.error);
	const org =
		unavailable || isWorkspaceUnavailableToUser(organization.error)
			? undefined
			: organization.data;

	return (
		<div className="space-y-6">
			<WorkspaceBreadcrumbs
				current={unavailable ? "Project" : (project.data?.name ?? "Project")}
				organizationId={organizationId}
				organizationName={org?.name}
			/>
			<ProjectContent project={project} isAdmin={org?.isAdmin === true} />
		</div>
	);
}

function ProjectContent({
	project,
	isAdmin,
}: {
	project: UseQueryResult<Project>;
	isAdmin: boolean;
}): JSX.Element {
	const [editing, setEditing] = useState(false);
	const renameButtonRef = useRef<HTMLButtonElement | null>(null);
	const headingRef = useRef<HTMLHeadingElement | null>(null);
	const wasEditing = useRef(false);

	useEffect(() => {
		if (wasEditing.current && !editing) {
			const target = renameButtonRef.current ?? headingRef.current;
			target?.focus({ preventScroll: true });
		}
		wasEditing.current = editing;
	}, [editing]);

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

	return (
		<div className="space-y-4">
			{editing ? (
				<RenameProject
					project={project.data}
					onCancel={() => setEditing(false)}
					onSaved={() => setEditing(false)}
				/>
			) : (
				<div className="flex flex-wrap items-center gap-2">
					<h1
						ref={headingRef}
						tabIndex={-1}
						className="text-2xl font-semibold tracking-tight text-foreground"
					>
						{project.data.name}
					</h1>
					{!project.data.archived && (
						<Button
							ref={renameButtonRef}
							variant="ghost"
							size="icon-sm"
							className="text-muted-foreground hover:text-foreground"
							aria-label="Rename project"
							title="Rename project"
							onClick={() => setEditing(true)}
						>
							<Pencil className="size-4" aria-hidden="true" />
						</Button>
					)}
				</div>
			)}
			<div className="flex flex-wrap items-center gap-2.5 text-sm text-muted-foreground">
				<ProjectStatusBadge archived={project.data.archived} />
				<span aria-hidden="true" className="text-border">
					·
				</span>
				<span className="font-mono text-xs tabular-nums">
					Version {project.data.version}
				</span>
			</div>
			{!editing && (
				<ProjectLifecycle project={project.data} isAdmin={isAdmin} />
			)}
		</div>
	);
}

export function ProjectPage({
	organizationId,
	projectId,
}: ProjectParams): JSX.Element {
	const org = uuid.safeParse(organizationId.toLowerCase());
	const id = uuid.safeParse(projectId.toLowerCase());
	if (org.success && id.success) {
		return (
			<ProjectDetails
				key={`${org.data}:${id.data}`}
				organizationId={org.data}
				projectId={id.data}
			/>
		);
	}
	return (
		<div className="space-y-6">
			<WorkspaceBreadcrumbs
				current="Invalid project link"
				organizationId={org.data}
			/>
			<Card className="max-w-md">
				<CardHeader>
					<CardTitle>
						<h1 className="text-xl font-semibold tracking-tight">
							Invalid project link
						</h1>
					</CardTitle>
					<CardDescription>
						The project identifier in this link is not valid.
					</CardDescription>
				</CardHeader>
				<CardContent>
					<Button asChild variant="outline">
						<Link to="/">
							<ArrowLeft aria-hidden="true" />
							Back to organizations
						</Link>
					</Button>
				</CardContent>
			</Card>
		</div>
	);
}
