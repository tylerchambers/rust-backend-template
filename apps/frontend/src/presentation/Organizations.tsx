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
import {
	isWorkspaceUnavailableToUser,
	workspaceError,
} from "../infrastructure/workspaceResponse";
import {
	LoadingNotice,
	LoadMoreButton,
	QueryErrorAlert,
} from "./shared/Feedback";
import { PageHeader } from "./shared/PageHeader";
import { RoleBadge } from "./shared/StatusBadge";

export function Organizations(): JSX.Element {
	const organizations = useInfiniteQuery(organizationList(useBackend()));
	const rows = organizations.data?.pages.flat();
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
				{organizations.isPending && (
					<LoadingNotice text="Loading organizations…" />
				)}
				{organizations.isError && (
					<QueryErrorAlert
						title={
							organizations.isFetchNextPageError
								? "Could not load more organizations"
								: "Could not load organizations"
						}
						message={workspaceError(organizations.error)}
						retrying={organizations.isFetching}
						onRetry={() => {
							if (organizations.isFetchNextPageError)
								void organizations.fetchNextPage();
							else void organizations.refetch();
						}}
					/>
				)}
				{rows && !isWorkspaceUnavailableToUser(organizations.error) && (
					<div className="flex flex-col gap-4">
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
						{organizations.hasNextPage &&
							!organizations.isFetchNextPageError && (
								<LoadMoreButton
									label="Load more organizations"
									loading={organizations.isFetchingNextPage}
									disabled={organizations.isFetching}
									onClick={() => void organizations.fetchNextPage()}
								/>
							)}
					</div>
				)}
			</section>
		</div>
	);
}
