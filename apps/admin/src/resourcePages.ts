import { infiniteQueryOptions } from "@tanstack/react-query";
import type { AdminApi } from "./api";
import type { TableSpec } from "./catalog";
import type { AuditFilters, ListScope } from "./models";

export function resourcePages<T extends Record<string, unknown>>(
	api: AdminApi,
	scope: ListScope,
	spec: TableSpec<T>,
	q: string,
	filters: AuditFilters,
) {
	return infiniteQueryOptions({
		queryKey: ["list", scope, q, filters] as const,
		initialPageParam: "",
		gcTime: 0,
		queryFn: ({ pageParam, signal }) =>
			api.list(
				scope,
				{ ...filters, ...(q && { q }), ...(pageParam && { after: pageParam }) },
				spec.schema,
				signal,
			),
		getNextPageParam: (page) => {
			const last = page.at(-1);
			return page.length === 50 && last !== undefined
				? spec.key(last)
				: undefined;
		},
	});
}
