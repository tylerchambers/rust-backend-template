import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Plus } from "lucide-react";
import type { JSX } from "react";
import { useBackend } from "../application/backend";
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
import { PagedQuery } from "./shared/PagedQuery";
import { PageHeader } from "./shared/PageHeader";
import { RoleBadge } from "./shared/StatusBadge";

export function Organizations(): JSX.Element {
	const organizations = useInfiniteQuery(organizationList(useBackend()));
	return (
		<div className="space-y-6">
			<PageHeader
				title="Organizations"
				actions={
					<Button asChild>
						<Link to="/organizations/new">
							<Plus aria-hidden="true" />
							New organization
						</Link>
					</Button>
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
					{(rows) => (
						<Table aria-label="Active organizations">
							<TableHeader>
								<TableRow>
									<TableHead scope="col">Organization</TableHead>
									<TableHead scope="col" className="w-32">
										Your role
									</TableHead>
								</TableRow>
							</TableHeader>
							<TableBody>
								{rows.length === 0 && (
									<TableRow>
										<TableCell
											colSpan={2}
											className="py-8 text-center text-muted-foreground"
										>
											No organizations yet.
										</TableCell>
									</TableRow>
								)}
								{rows.map((org) => (
									<TableRow key={org.id}>
										<TableCell className="font-medium">
											<Link
												to="/organizations/$organizationId"
												params={{ organizationId: org.id }}
												className="rounded-sm text-primary underline-offset-4 hover:underline"
											>
												{org.name}
											</Link>
										</TableCell>
										<TableCell>
											<RoleBadge isAdmin={org.isAdmin} />
										</TableCell>
									</TableRow>
								))}
							</TableBody>
						</Table>
					)}
				</PagedQuery>
			</section>
		</div>
	);
}
