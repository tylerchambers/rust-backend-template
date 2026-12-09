import { CollectionFilter } from "@repo/ui/components/collection";
import { type DataColumn, DataTable } from "@repo/ui/components/data-table";
import { PageSection, SectionHeader } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Plus } from "lucide-react";
import {
	type JSX,
	type ReactNode,
	useEffect,
	useId,
	useMemo,
	useRef,
	useState,
} from "react";
import { useBackend } from "../application/backend";
import { workspaceName } from "../domain/workspace";
import { type Project, projectList } from "../infrastructure/projects";
import { ProjectLifecycle } from "./projects/ProjectLifecycle";
import { PagedQuery } from "./shared/PagedQuery";
import { ProjectStatusBadge } from "./shared/StatusBadge";

const projectColumns: DataColumn<Project>[] = [
	{
		accessorKey: "name",
		header: "Project",
		meta: { kind: "primary" },
		cell: ({ row: { original: project } }) => (
			<Link
				to="/organizations/$organizationId/projects/$projectId"
				params={{
					organizationId: project.organizationId,
					projectId: project.id,
				}}
				className="text-link"
			>
				{project.name}
			</Link>
		),
	},
	{
		accessorKey: "archived",
		header: "Status",
		meta: { headerClassName: "w-28", mobileLabel: "Status" },
		cell: ({ row }) => <ProjectStatusBadge archived={row.original.archived} />,
	},
];

const getProjectId = (project: Project) => project.id;

export function Projects({
	organizationId,
}: {
	organizationId: string;
}): JSX.Element {
	const client = useBackend();
	const searchId = useId();
	const scopeButton = useRef<HTMLButtonElement>(null);
	const [archived, setArchived] = useState(false);
	const [draft, setDraft] = useState("");
	const [query, setQuery] = useState("");
	const term = draft.trim();
	const valid = !term || workspaceName.safeParse(term).success;
	const ready = valid && term === query;

	useEffect(() => {
		if (!valid || term === query) return;
		const timer = window.setTimeout(() => setQuery(term), 250);
		return () => window.clearTimeout(timer);
	}, [valid, term, query]);

	function updateFilter(value: string) {
		setDraft(value);
		if (!value.trim()) setQuery("");
	}

	const projects = useInfiniteQuery({
		...projectList(client, organizationId, query, archived),
		enabled: ready,
	});
	const archivedList = useInfiniteQuery({
		...projectList(client, organizationId, "", true),
		enabled: !archived,
	});
	const hasArchives =
		archivedList.isSuccess && Boolean(archivedList.data.pages[0]?.length);
	const columns = useMemo<DataColumn<Project>[]>(() => {
		if (!archived) return projectColumns;
		return [
			...projectColumns,
			{
				id: "actions",
				header: "Actions",
				meta: { kind: "actions" },
				cell: ({ row }) =>
					projects.isSuccess && (
						<ProjectLifecycle
							project={row.original}
							fallbackFocusRef={scopeButton}
						/>
					),
			},
		];
	}, [archived, projects.isSuccess]);

	function renderProjects(rows: Project[], empty: ReactNode) {
		return (
			<DataTable
				data={rows}
				columns={columns}
				getRowId={getProjectId}
				label={archived ? "Archived projects" : "Projects"}
				narrowLayout="stacked"
				empty={empty}
			/>
		);
	}

	return (
		<PageSection
			aria-label="Organization projects"
			aria-busy={valid && (!ready || projects.isFetching)}
			className="space-y-3"
		>
			<SectionHeader
				title="Projects"
				actions={
					<>
						{(archived || hasArchives) && (
							<Button
								ref={scopeButton}
								variant="outline"
								onClick={() => {
									setArchived(!archived);
									updateFilter("");
								}}
							>
								{archived ? "View active" : "View archived"}
							</Button>
						)}
						<div className="flex min-w-0 max-w-full items-center gap-2">
							<Button asChild>
								<Link
									to="/organizations/$organizationId/projects/new"
									params={{ organizationId }}
								>
									<Plus aria-hidden="true" />
									New project
								</Link>
							</Button>
							<CollectionFilter
								id={searchId}
								label="Filter projects"
								placeholder="Filter projects..."
								value={draft}
								onValueChange={updateFilter}
								aria-invalid={!valid || undefined}
								aria-describedby={valid ? undefined : `${searchId}-error`}
							/>
						</div>
					</>
				}
			/>
			{!valid ? (
				<p
					id={`${searchId}-error`}
					className="text-xs text-destructive-text"
					role="alert"
				>
					Use 1–120 characters with no control characters.
				</p>
			) : !ready || projects.isPending ? (
				renderProjects(
					[],
					<span role="status">
						{term ? "Filtering projects…" : "Loading projects…"}
					</span>,
				)
			) : (
				<PagedQuery
					query={projects}
					errorTitle="Could not load projects"
					loadMoreErrorTitle="Could not load more projects"
					loadingText="Loading projects…"
					loadMoreLabel="Load more projects"
				>
					{(rows) =>
						renderProjects(
							rows,
							query
								? "No matching projects."
								: archived
									? "No archived projects."
									: "No projects yet.",
						)
					}
				</PagedQuery>
			)}
			{ready && query && projects.isSuccess && (
				<p className="text-sm text-secondary-foreground" role="status">
					Results for “{query}”. Recent changes may take a moment to appear.
				</p>
			)}
		</PageSection>
	);
}
