import type { ComponentProps, JSX, ReactNode } from "react";
import { LoadingNotice, LoadMoreButton, QueryErrorAlert } from "./feedback";

type Props<T> = {
	rows: T[] | undefined;
	loadingText?: string | undefined;
	error?: ComponentProps<typeof QueryErrorAlert> | undefined;
	loadMore?: ComponentProps<typeof LoadMoreButton> | undefined;
	children: (rows: T[]) => ReactNode;
};

export function PagedCollection<T>({
	rows,
	loadingText,
	error,
	loadMore,
	children,
}: Props<T>): JSX.Element {
	return (
		<>
			{loadingText !== undefined && <LoadingNotice text={loadingText} />}
			{error && <QueryErrorAlert {...error} />}
			{rows && (
				<div className="flex flex-col gap-3">
					{children(rows)}
					{loadMore && <LoadMoreButton {...loadMore} />}
				</div>
			)}
		</>
	);
}
