import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { JSX } from "react";
import { useBackend } from "../application/backend";
import {
	Table,
	TableBody,
	TableCell,
	TableHead,
	TableHeader,
	TableRow,
} from "../components/ui/table";
import { projectList } from "../infrastructure/projects";
import {
	isWorkspaceUnavailableToUser,
	workspaceError,
} from "../infrastructure/workspaceResponse";
import {
	LoadingNotice,
	LoadMoreButton,
	QueryErrorAlert,
} from "./shared/Feedback";
import { ProjectStatusBadge } from "./shared/StatusBadge";

export function Projects({
	organizationId,
}: {
	organizationId: string;
}): JSX.Element {
	const client = useBackend();
	const projects = useInfiniteQuery(projectList(client, organizationId));
	const rows = projects.data?.pages.flat();

	return (
		<section
			aria-label="Organization projects"
			aria-busy={projects.isFetching}
			className="space-y-4"
		>
			{projects.isPending && <LoadingNotice text="Loading projects…" />}
			{projects.isError && (
				<QueryErrorAlert
					title={
						projects.isFetchNextPageError
							? "Could not load more projects"
							: "Could not load projects"
					}
					message={workspaceError(projects.error)}
					retrying={projects.isFetching}
					onRetry={() => {
						if (projects.isFetchNextPageError) void projects.fetchNextPage();
						else void projects.refetch();
					}}
				/>
			)}
			{rows && !isWorkspaceUnavailableToUser(projects.error) && (
				<div className="flex flex-col gap-4">
					<Table aria-label="Projects">
						<TableHeader>
							<TableRow>
								<TableHead scope="col">Project</TableHead>
								<TableHead scope="col" className="w-28">
									Status
								</TableHead>
								<TableHead scope="col" className="w-24">
									Version
								</TableHead>
							</TableRow>
						</TableHeader>
						<TableBody>
							{rows.length === 0 && (
								<TableRow>
									<TableCell
										colSpan={3}
										className="py-8 text-center text-muted-foreground"
									>
										No projects yet.
									</TableCell>
								</TableRow>
							)}
							{rows.map((project) => (
								<TableRow key={project.id}>
									<TableCell className="font-medium">
										<Link
											to="/organizations/$organizationId/projects/$projectId"
											params={{ organizationId, projectId: project.id }}
											className="rounded-sm text-primary underline-offset-4 hover:underline"
										>
											{project.name}
										</Link>
									</TableCell>
									<TableCell>
										<ProjectStatusBadge archived={project.archived} />
									</TableCell>
									<TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
										{project.version}
									</TableCell>
								</TableRow>
							))}
						</TableBody>
					</Table>
					{projects.hasNextPage && !projects.isFetchNextPageError && (
						<LoadMoreButton
							label="Load more projects"
							loading={projects.isFetchingNextPage}
							disabled={projects.isFetching}
							onClick={() => void projects.fetchNextPage()}
						/>
					)}
				</div>
			)}
		</section>
	);
}
