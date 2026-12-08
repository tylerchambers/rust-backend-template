import { LogOut, RefreshCw } from "lucide-react";
import { type JSX, useRef, useState } from "react";
import { useSessionManagement } from "../application/sessionManagement";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import {
	isSessionUnavailable,
	type SessionChange,
} from "../infrastructure/sessions";
import { workspaceError } from "../infrastructure/workspaceResponse";
import { cn } from "../lib/utils";
import { ConfirmAction } from "./ConfirmAction";
import { QueryErrorAlert, StatusNotice } from "./shared/Feedback";
import { PagedQuery } from "./shared/PagedQuery";
import { SectionHeader } from "./shared/PageHeader";

function details(change: SessionChange): string {
	switch (change.kind) {
		case "rotate":
			return "The old credential for this browser will stop working.";
		case "revokeAll":
			return "This signs out every browser, including this one. You'll need a new sign-in link.";
		case "revoke":
			return change.isCurrent
				? `Revoke your current session (${change.id})? This browser will be signed out.`
				: `Revoke session ${change.id}? That browser will be signed out.`;
	}
}

export function Sessions(): JSX.Element {
	const { sessions, update } = useSessionManagement();
	const [selected, setSelected] = useState<SessionChange | null>(null);
	const rotateRef = useRef<HTMLButtonElement | null>(null);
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
					<>
						<Button
							ref={rotateRef}
							variant="outline"
							size="sm"
							disabled={locked}
							onClick={() => beginChange({ kind: "rotate" })}
						>
							<RefreshCw aria-hidden="true" />
							Rotate current session
						</Button>
						<Button
							variant="destructiveGhost"
							size="sm"
							disabled={locked}
							onClick={() => beginChange({ kind: "revokeAll" })}
						>
							<LogOut aria-hidden="true" />
							Sign out everywhere
						</Button>
					</>
				}
			/>
			{selected && (
				<ConfirmAction
					destructive={selected.kind !== "rotate"}
					label={
						selected.kind === "rotate"
							? "Confirm rotation"
							: "Confirm revocation"
					}
					description={details(selected)}
					submit={async () => {
						// Failures surface through update.isError below, as they did
						// before the confirmation became a dialog.
						await update.mutateAsync(selected).catch(() => undefined);
					}}
					onCancel={() => setSelected(null)}
					onSuccess={() => setSelected(null)}
					fallbackFocusRef={rotateRef}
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
						update.variables.kind === "rotate"
							? "Current session rotated."
							: update.variables.kind === "revoke"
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
													<span
														className={cn(
															"font-mono text-xs sm:text-sm text-foreground",
															session.isCurrent
																? "font-semibold"
																: "font-normal",
														)}
													>
														{session.id}
													</span>
													{session.isCurrent && (
														<Badge variant="success">Current session</Badge>
													)}
												</div>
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
												aria-label={`Revoke session ${session.id}`}
												disabled={locked}
												onClick={() =>
													beginChange({
														kind: "revoke",
														id: session.id,
														isCurrent: session.isCurrent,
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
