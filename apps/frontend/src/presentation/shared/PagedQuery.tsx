import type { InfiniteData } from "@tanstack/react-query";
import { type JSX, type ReactNode, useMemo } from "react";
import {
	isWorkspaceUnavailableToUser,
	workspaceError,
} from "../../infrastructure/workspaceResponse";
import { LoadingNotice, LoadMoreButton, QueryErrorAlert } from "./Feedback";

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
		<>
			{query.isPending && <LoadingNotice text={loadingText} />}
			{query.isError && (
				<QueryErrorAlert
					title={query.isFetchNextPageError ? loadMoreErrorTitle : errorTitle}
					message={workspaceError(query.error)}
					retrying={query.isFetching}
					onRetry={() => {
						if (query.isFetchNextPageError) void query.fetchNextPage();
						else void query.refetch();
					}}
				/>
			)}
			{rows && !hideRows(query.error) && (
				<div className="flex flex-col gap-3">
					{children(rows)}
					{query.hasNextPage && !query.isFetchNextPageError && (
						<LoadMoreButton
							label={loadMoreLabel}
							loading={query.isFetchingNextPage}
							disabled={query.isFetching || loadMoreDisabled}
							onClick={() => void query.fetchNextPage()}
						/>
					)}
				</div>
			)}
		</>
	);
}
