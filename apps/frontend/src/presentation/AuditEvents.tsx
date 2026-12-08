import { useInfiniteQuery } from "@tanstack/react-query";
import type { JSX } from "react";
import { useBackend } from "../application/backend";
import { auditEvents } from "../infrastructure/audit";
import { PagedQuery } from "./shared/PagedQuery";
import { SectionHeader } from "./shared/PageHeader";

export function AuditEvents({
	organizationId,
}: {
	organizationId: string;
}): JSX.Element {
	const events = useInfiniteQuery(auditEvents(useBackend(), organizationId));

	return (
		<section
			aria-label="Audit events"
			aria-busy={events.isFetching}
			className="space-y-4"
		>
			<SectionHeader
				title="Audit events"
				{...(events.data?.pages.some((page) => page.length > 0)
					? { description: "Newest first" }
					: {})}
			/>
			<PagedQuery
				query={events}
				errorTitle="Could not load audit events"
				loadMoreErrorTitle="Could not load more events"
				loadingText="Loading events…"
				loadMoreLabel="Load more events"
			>
				{(rows) =>
					rows.length === 0 ? (
						<div className="rounded-lg border bg-card px-4 py-8 text-center text-sm text-muted-foreground">
							No events recorded yet.
						</div>
					) : (
						<div className="overflow-hidden rounded-lg border bg-card">
							<ol aria-label="Events" className="divide-y divide-border">
								{rows.map((event) => (
									<li key={event.id} className="space-y-1.5 px-4 py-3.5">
										<div className="flex flex-wrap items-baseline justify-between gap-2">
											<span className="font-mono text-sm font-medium text-foreground">
												{event.action}
											</span>
											<time
												dateTime={event.occurredAt}
												className="text-xs text-muted-foreground tabular-nums"
											>
												{new Date(event.occurredAt).toLocaleString()}
											</time>
										</div>
										<div className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
											<span>
												Actor:{" "}
												<span className="font-mono text-foreground">
													{event.actorId}
												</span>
											</span>
											<span>
												Subject:{" "}
												<span className="font-mono text-foreground">
													{event.subject}
												</span>
											</span>
										</div>
									</li>
								))}
							</ol>
						</div>
					)
				}
			</PagedQuery>
		</section>
	);
}
