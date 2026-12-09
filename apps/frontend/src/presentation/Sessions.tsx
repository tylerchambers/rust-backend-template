import { LogOut } from "lucide-react";
import { type JSX, useRef, useState } from "react";
import { useSessionManagement } from "../application/sessionManagement";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import {
	isSessionUnavailable,
	type SessionChange,
} from "../infrastructure/sessions";
import { workspaceError } from "../infrastructure/workspaceResponse";
import { ConfirmAction } from "./ConfirmAction";
import { QueryErrorAlert, StatusNotice } from "./shared/Feedback";
import { PagedQuery } from "./shared/PagedQuery";
import { SectionHeader } from "./shared/PageHeader";

const countries = new Intl.DisplayNames(undefined, { type: "region" });

function details(change: SessionChange): string {
	switch (change.kind) {
		case "revokeAll":
			return "This signs out every browser, including this one.";
		case "revoke":
			return change.isCurrent
				? "This browser will be signed out."
				: `Sign out ${change.deviceLabel}?`;
	}
}

export function Sessions(): JSX.Element {
	const { sessions, update } = useSessionManagement();
	const [selected, setSelected] = useState<SessionChange | null>(null);
	const signOutRef = useRef<HTMLButtonElement | null>(null);
	const locked = selected !== null || update.isPending;

	function beginChange(change: SessionChange): void {
		update.reset();
		setSelected(change);
	}

	return (
		<section
			aria-labelledby="sessions-title"
			aria-busy={sessions.isFetching}
			className="space-y-4"
		>
			<SectionHeader
				id="sessions-title"
				title="Sessions"
				actions={
					<Button
						ref={signOutRef}
						variant="destructiveGhost"
						size="sm"
						disabled={locked}
						onClick={() => beginChange({ kind: "revokeAll" })}
					>
						<LogOut aria-hidden="true" />
						Sign out everywhere
					</Button>
				}
			/>
			{selected && (
				<ConfirmAction
					destructive
					label="Confirm revocation"
					description={details(selected)}
					submit={async () => {
						await update.mutateAsync(selected).catch(() => undefined);
					}}
					onCancel={() => setSelected(null)}
					onSuccess={() => setSelected(null)}
					fallbackFocusRef={signOutRef}
				/>
			)}
			{update.isError && (
				<QueryErrorAlert
					title="Session change not confirmed"
					message={workspaceError(update.error)}
				/>
			)}
			{update.isSuccess && (
				<StatusNotice
					message={
						update.variables.kind === "revoke"
							? "Session revoked."
							: "All sessions revoked."
					}
				/>
			)}
			<PagedQuery
				query={sessions}
				errorTitle="Could not load sessions"
				loadMoreErrorTitle="Could not load more sessions"
				loadingText="Loading sessions…"
				loadMoreLabel="Load more sessions"
				hideRows={isSessionUnavailable}
				loadMoreDisabled={locked}
			>
				{(rows) =>
					rows.length === 0 ? (
						<div className="rounded-lg border bg-card px-4 py-8 text-center text-sm text-muted-foreground">
							No active sessions.
						</div>
					) : (
						<div className="overflow-hidden rounded-lg border bg-card">
							<ul
								aria-label="Active sessions"
								className="divide-y divide-border"
							>
								{rows.map((session) => (
									<li key={session.id} className="px-4 py-3.5">
										<div className="flex flex-wrap items-center justify-between gap-3">
											<div className="min-w-0 space-y-1">
												<div className="flex flex-wrap items-center gap-2">
													<span className="text-sm font-medium text-foreground">
														{session.deviceLabel}
													</span>
													{session.isCurrent && (
														<Badge variant="success">Current session</Badge>
													)}
												</div>
												<p className="text-xs text-muted-foreground">
													{session.countryCode
														? `Logged in from ${countries.of(session.countryCode)} (approximate)`
														: "Location unavailable"}
												</p>
												<p className="text-xs text-muted-foreground tabular-nums">
													Last active{" "}
													<time dateTime={session.lastSeenAt}>
														{new Date(session.lastSeenAt).toLocaleString()}
													</time>{" "}
													· Expires{" "}
													<time dateTime={session.expiresAt}>
														{new Date(session.expiresAt).toLocaleString()}
													</time>
												</p>
											</div>
											<Button
												variant="destructiveGhost"
												size="sm"
												aria-label={
													session.isCurrent
														? "Revoke current session"
														: `Revoke session: ${session.deviceLabel}`
												}
												disabled={locked}
												onClick={() =>
													beginChange({
														kind: "revoke",
														id: session.id,
														isCurrent: session.isCurrent,
														deviceLabel: session.deviceLabel,
													})
												}
											>
												Revoke
											</Button>
										</div>
									</li>
								))}
							</ul>
						</div>
					)
				}
			</PagedQuery>
		</section>
	);
}
