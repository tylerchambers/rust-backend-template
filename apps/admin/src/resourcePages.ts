import { infiniteQueryOptions } from "@tanstack/react-query";
import { nextPageCursor } from "rust-backend-template-sdk";
import type { AdminApi } from "./api";
import type { AuditFilters, ListScope } from "./models";
import { type CollectionSpec, resourceListKey } from "./resources";

export function resourcePages<T extends Record<string, unknown>>(
	api: AdminApi,
	scope: ListScope,
	spec: CollectionSpec<T>,
	q: string,
	filters: AuditFilters,
) {
	return infiniteQueryOptions({
		queryKey: resourceListKey(scope, q, filters),
		initialPageParam: "",
		gcTime: 0,
		queryFn: ({ pageParam, signal }) =>
			api.list(
				scope,
				{ ...filters, ...(q && { q }), ...(pageParam && { after: pageParam }) },
				spec.schema,
				signal,
			),
		getNextPageParam: (page) => nextPageCursor(page, spec.key),
	});
}
