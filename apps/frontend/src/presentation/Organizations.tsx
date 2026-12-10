import { type DataColumn, DataTable } from "@repo/ui/components/data-table";
import { PageHeader } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Plus } from "lucide-react";
import { type JSX, useMemo, useRef, useState } from "react";
import { useBackend } from "../application/backend";
import { useOrganizationChange } from "../application/organizationLifecycle";
import {
	type Organization,
	organizationList,
} from "../infrastructure/organizations";
import { ConfirmAction } from "./ConfirmAction";
import { PagedQuery } from "./shared/PagedQuery";

type ListedOrganization = Pick<Organization, "id" | "name" | "isAdmin"> & {
	workSsoRequired: boolean;
};

const activeColumns: DataColumn<ListedOrganization>[] = [
	{
		accessorKey: "name",
		header: "Organization",
		meta: { kind: "primary" },
		cell: ({ row: { original: org } }) => (
			<Link
				to={
					org.workSsoRequired
						? "/organizations/$organizationId/sso"
						: "/organizations/$organizationId"
				}
				params={{ organizationId: org.id }}
				className="text-link"
			>
				{org.name}
				{org.workSsoRequired && " — Work SSO required"}
			</Link>
		),
	},
];

export function Organizations(): JSX.Element {
	const client = useBackend();
	const changeOrganization = useOrganizationChange();
	const [archived, setArchived] = useState(false);
	const [restoreId, setRestoreId] = useState<string | null>(null);
	const filter = useRef<HTMLButtonElement>(null);
	const activeList = useInfiniteQuery({
		...organizationList(client),
		enabled: !archived,
	});
	const archivedList = useInfiniteQuery(organizationList(client, true));
	const organizations = archived ? archivedList : activeList;
	const hasArchives =
		archivedList.isSuccess && Boolean(archivedList.data.pages[0]?.length);
	const columns = useMemo<DataColumn<ListedOrganization>[]>(
		() =>
			archived
				? [
						{
							accessorKey: "name",
							header: "Organization",
							meta: { kind: "primary" },
						},
						{
							id: "actions",
							header: "Actions",
							meta: { kind: "actions" },
							cell: ({ row: { original: org } }) =>
								org.isAdmin && (
									<Button
										variant="ghost"
										size="sm"
										disabled={!organizations.isSuccess}
										onClick={() => setRestoreId(org.id)}
									>
										Restore
									</Button>
								),
						},
					]
				: activeColumns,
		[archived, organizations.isSuccess],
	);
	return (
		<div className="space-y-6">
			<PageHeader
				title="Organizations"
				actions={
					<>
						{(archived || hasArchives) && (
							<Button
								ref={filter}
								variant="outline"
								onClick={() => setArchived(!archived)}
							>
								{archived ? "View active" : "View archived"}
							</Button>
						)}
						<Button asChild>
							<Link to="/organizations/new">
								<Plus aria-hidden="true" />
								New organization
							</Link>
						</Button>
					</>
				}
			/>
			<section
				aria-label="Your organizations"
				aria-busy={organizations.isFetching}
				className="space-y-4"
			>
				<PagedQuery
					query={organizations}
					errorTitle="Could not load organizations"
					loadMoreErrorTitle="Could not load more organizations"
					loadingText="Loading organizations…"
					loadMoreLabel="Load more organizations"
				>
					{(rows) => {
						const restore =
							archived && restoreId && organizations.isSuccess
								? rows.find((org) => org.id === restoreId && org.isAdmin)
								: undefined;
						return (
							<>
								<DataTable
									label={
										archived ? "Archived organizations" : "Active organizations"
									}
									data={rows}
									columns={columns}
									getRowId={(org) => org.id}
									narrowLayout={archived ? "stacked" : "table"}
									empty={
										archived
											? "No archived organizations."
											: "No organizations yet."
									}
								/>
								{restore && (
									<ConfirmAction
										label="Restore organization"
										description={`Restore ${restore.name} so members can access it again?`}
										submit={() =>
											changeOrganization(restore.id, { kind: "restore" })
										}
										onCancel={() => setRestoreId(null)}
										onSuccess={() => setRestoreId(null)}
										fallbackFocusRef={filter}
									/>
								)}
							</>
						);
					}}
				</PagedQuery>
			</section>
		</div>
	);
}
