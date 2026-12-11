import { CollectionFilter } from "@repo/ui/components/collection";
import { DataTable } from "@repo/ui/components/data-table";
import {
	PageHeader,
	PageSection,
	SectionHeader,
} from "@repo/ui/components/page-header";
import { PagedCollection } from "@repo/ui/components/paged-collection";
import { useInfiniteQuery } from "@tanstack/react-query";
import { type JSX, type ReactNode, useEffect, useMemo, useState } from "react";
import { AuditFilter } from "./AuditFilter";
import { errorMessage } from "./api";
import type { TableSpec } from "./catalog";
import { useAdminApi } from "./context";
import type { AuditFilters, ListScope } from "./models";
import { resourcePages } from "./resourcePages";

export function CollectionView<T extends Record<string, unknown>>({
	title,
	spec,
	scope,
	nested = false,
	action,
}: {
	title: string;
	spec: TableSpec<T>;
	scope: ListScope;
	nested?: boolean;
	action?: ReactNode;
}): JSX.Element {
	const api = useAdminApi();
	const [search, setSearch] = useState("");
	const [q, setQuery] = useState("");
	const [filters, setFilters] = useState<AuditFilters>({});
	useEffect(() => {
		if (!search.trim()) {
			setQuery("");
			return;
		}
		const timer = setTimeout(() => setQuery(search.trim()), 250);
		return () => clearTimeout(timer);
	}, [search]);
	const result = useInfiniteQuery(resourcePages(api, scope, spec, q, filters));
	const rows = useMemo(() => result.data?.pages.flat() ?? [], [result.data]);
	const filtered = q !== "" || Object.keys(filters).length > 0;
	const noun = title.toLowerCase();
	const Heading = nested ? SectionHeader : PageHeader;
	return (
		<PageSection aria-label={title}>
			<Heading
				title={title}
				actions={
					<>
						{action}
						<CollectionFilter
							label={`Search ${noun}`}
							placeholder={`Search ${noun}`}
							maxLength={200}
							value={search}
							onValueChange={setSearch}
						/>
					</>
				}
			/>
			{scope.resource === "audit-log" && <AuditFilter apply={setFilters} />}
			<PagedCollection
				rows={rows}
				loadingText={result.isPending ? `Loading ${noun}…` : undefined}
				error={
					result.isError
						? {
								title: result.isFetchNextPageError
									? `Could not load more ${noun}`
									: `Could not load ${noun}`,
								message: errorMessage(result.error),
								retrying: result.isFetching,
								onRetry: () => {
									if (result.isFetchNextPageError) void result.fetchNextPage();
									else void result.refetch();
								},
							}
						: undefined
				}
				loadMore={
					result.hasNextPage && !result.isFetchNextPageError
						? {
								label: `Load more ${noun}`,
								loading: result.isFetchingNextPage,
								disabled: result.isFetching || search.trim() !== q,
								onClick: () => {
									void result.fetchNextPage();
								},
							}
						: undefined
				}
			>
				{(data) => (
					<DataTable
						data={data}
						columns={spec.columns}
						getRowId={spec.key}
						label={title}
						narrowLayout="stacked"
						empty={
							result.isPending
								? "Loading…"
								: result.isError
									? "Results unavailable."
									: filtered
										? `No matching ${noun === "audit log" ? "audit events" : noun}.`
										: `No ${noun === "audit log" ? "audit events" : noun} yet.`
						}
					/>
				)}
			</PagedCollection>
		</PageSection>
	);
}
