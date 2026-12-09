import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { type JSX, useId, useRef, useState } from "react";
import { useBackend } from "../application/backend";
import { Button } from "../components/ui/button";
import { Input } from "../components/ui/input";
import {
	Table,
	TableBody,
	TableCell,
	TableHead,
	TableHeader,
	TableRow,
} from "../components/ui/table";
import { workspaceName } from "../domain/workspace";
import { projectList } from "../infrastructure/projects";
import { ProjectLifecycle } from "./projects/ProjectLifecycle";
import { FormField } from "./shared/FormField";
import { PagedQuery } from "./shared/PagedQuery";
import { ProjectStatusBadge } from "./shared/StatusBadge";

export function Projects({
	organizationId,
}: {
	organizationId: string;
}): JSX.Element {
	const client = useBackend();
	const searchId = useId();
	const filter = useRef<HTMLButtonElement>(null);
	const [archived, setArchived] = useState(false);
	const [draft, setDraft] = useState("");
	const [query, setQuery] = useState("");
	const term = draft.trim();
	const valid = !term || workspaceName.safeParse(term).success;
	const projects = useInfiniteQuery(
		projectList(client, organizationId, query, archived),
	);
	const archivedList = useInfiniteQuery({
		...projectList(client, organizationId, "", true),
		enabled: !archived,
	});
	const hasArchives =
		archivedList.isSuccess && Boolean(archivedList.data.pages[0]?.length);

	return (
		<section
			aria-label="Organization projects"
			aria-busy={projects.isFetching}
			className="space-y-4"
		>
			<form
				aria-label="Project search"
				className="flex flex-wrap items-end gap-2"
				onSubmit={(event) => {
					event.preventDefault();
					if (!valid) return;
					if (term === query) void projects.refetch();
					else setQuery(term);
				}}
			>
				<FormField
					id={searchId}
					label="Search projects"
					error={
						valid
							? undefined
							: "Use 1–120 characters with no control characters."
					}
				>
					<Input
						id={searchId}
						type="search"
						value={draft}
						aria-invalid={!valid || undefined}
						aria-describedby={valid ? undefined : `${searchId}-error`}
						onChange={(event) => setDraft(event.currentTarget.value)}
					/>
				</FormField>
				<Button type="submit" variant="outline" disabled={!valid}>
					Search
				</Button>
				{query && (
					<Button
						type="button"
						variant="ghost"
						onClick={() => {
							setDraft("");
							setQuery("");
						}}
					>
						Clear search
					</Button>
				)}
				{(archived || hasArchives) && (
					<Button
						ref={filter}
						type="button"
						variant="ghost"
						onClick={() => {
							setArchived(!archived);
							setDraft("");
							setQuery("");
						}}
					>
						{archived ? "View active" : "View archived"}
					</Button>
				)}
			</form>
			{query && (
				<p className="text-sm text-muted-foreground" role="status">
					Results for “{query}”. Recent changes may take a moment to appear.
				</p>
			)}
			<PagedQuery
				query={projects}
				errorTitle="Could not load projects"
				loadMoreErrorTitle="Could not load more projects"
				loadingText="Loading projects…"
				loadMoreLabel="Load more projects"
			>
				{(rows) => (
					<Table aria-label={archived ? "Archived projects" : "Projects"}>
						<TableHeader>
							<TableRow>
								<TableHead scope="col">Project</TableHead>
								<TableHead scope="col" className="w-28">
									Status
								</TableHead>
								<TableHead scope="col" className="w-24">
									Version
								</TableHead>
								{archived && <TableHead scope="col">Actions</TableHead>}
							</TableRow>
						</TableHeader>
						<TableBody>
							{rows.length === 0 && (
								<TableRow>
									<TableCell
										colSpan={archived ? 4 : 3}
										className="py-8 text-center text-muted-foreground"
									>
										{query
											? "No matching projects."
											: archived
												? "No archived projects."
												: "No projects yet."}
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
									{archived && (
										<TableCell>
											{projects.isSuccess && (
												<ProjectLifecycle
													project={project}
													fallbackFocusRef={filter}
												/>
											)}
										</TableCell>
									)}
								</TableRow>
							))}
						</TableBody>
					</Table>
				)}
			</PagedQuery>
		</section>
	);
}
