import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Plus } from "lucide-react";
import { type JSX, useRef, useState } from "react";
import { useBackend } from "../application/backend";
import { applyOrganizationChange } from "../application/organizationLifecycle";
import { Button } from "../components/ui/button";
import {
	Table,
	TableBody,
	TableCell,
	TableHead,
	TableHeader,
	TableRow,
} from "../components/ui/table";
import { organizationList } from "../infrastructure/organizations";
import { ConfirmAction } from "./ConfirmAction";
import { PagedQuery } from "./shared/PagedQuery";
import { PageHeader } from "./shared/PageHeader";

export function Organizations(): JSX.Element {
	const client = useBackend();
	const cache = useQueryClient();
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
	return (
		<div className="space-y-6">
			<PageHeader
				title="Organizations"
				actions={
					<div className="flex items-center gap-2">
						{(archived || hasArchives) && (
							<Button
								ref={filter}
								variant="ghost"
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
					</div>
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
								<Table
									aria-label={
										archived ? "Archived organizations" : "Active organizations"
									}
								>
									<TableHeader>
										<TableRow>
											<TableHead scope="col">Organization</TableHead>
										</TableRow>
									</TableHeader>
									<TableBody>
										{rows.length === 0 && (
											<TableRow>
												<TableCell className="py-8 text-center text-muted-foreground">
													{archived
														? "No archived organizations."
														: "No organizations yet."}
												</TableCell>
											</TableRow>
										)}
										{rows.map((org) => (
											<TableRow key={org.id}>
												<TableCell className="font-medium">
													{archived ? (
														<div className="flex items-center justify-between gap-3">
															{org.name}
															{org.isAdmin && (
																<Button
																	variant="ghost"
																	size="sm"
																	disabled={!organizations.isSuccess}
																	onClick={() => setRestoreId(org.id)}
																>
																	Restore
																</Button>
															)}
														</div>
													) : (
														<Link
															to="/organizations/$organizationId"
															params={{ organizationId: org.id }}
															className="rounded-sm text-primary underline-offset-4 hover:underline"
														>
															{org.name}
														</Link>
													)}
												</TableCell>
											</TableRow>
										))}
									</TableBody>
								</Table>
								{restore && (
									<ConfirmAction
										label="Restore organization"
										description={`Restore ${restore.name} so members can access it again?`}
										submit={() =>
											applyOrganizationChange(client, cache, restore.id, {
												kind: "restore",
											})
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
