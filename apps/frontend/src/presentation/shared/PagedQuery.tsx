import { PagedCollection } from "@repo/ui/components/paged-collection";
import type { InfiniteData } from "@tanstack/react-query";
import { type JSX, type ReactNode, useMemo } from "react";
import {
	isWorkspaceUnavailableToUser,
	workspaceError,
} from "../../infrastructure/workspaceResponse";

type PagedQueryResult<TRow> = {
	data: InfiniteData<TRow[]> | undefined;
	error: unknown;
	isPending: boolean;
	isError: boolean;
	isFetching: boolean;
	isFetchNextPageError: boolean;
	isFetchingNextPage: boolean;
	hasNextPage: boolean;
	refetch: () => Promise<unknown>;
	fetchNextPage: () => Promise<unknown>;
};

type Props<TRow> = {
	query: PagedQueryResult<TRow>;
	errorTitle: string;
	loadMoreErrorTitle?: string;
	loadingText: string;
	loadMoreLabel: string;
	hideRows?: (error: unknown) => boolean;
	loadMoreDisabled?: boolean;
	children: (rows: TRow[]) => ReactNode;
};

export function PagedQuery<TRow>({
	query,
	errorTitle,
	loadMoreErrorTitle = errorTitle,
	loadingText,
	loadMoreLabel,
	hideRows = isWorkspaceUnavailableToUser,
	loadMoreDisabled = false,
	children,
}: Props<TRow>): JSX.Element {
	const pages = query.data?.pages;
	const rows = useMemo(
		() => (pages?.length === 1 ? pages[0] : pages?.flat()),
		[pages],
	);
	return (
		<PagedCollection
			rows={rows && hideRows(query.error) ? undefined : rows}
			loadingText={query.isPending ? loadingText : undefined}
			error={
				query.isError
					? {
							title: query.isFetchNextPageError
								? loadMoreErrorTitle
								: errorTitle,
							message: workspaceError(query.error),
							retrying: query.isFetching,
							onRetry: () => {
								if (query.isFetchNextPageError) void query.fetchNextPage();
								else void query.refetch();
							},
						}
					: undefined
			}
			loadMore={
				query.hasNextPage && !query.isFetchNextPageError
					? {
							label: loadMoreLabel,
							loading: query.isFetchingNextPage,
							disabled: query.isFetching || loadMoreDisabled,
							onClick: () => void query.fetchNextPage(),
						}
					: undefined
			}
		>
			{children}
		</PagedCollection>
	);
}
