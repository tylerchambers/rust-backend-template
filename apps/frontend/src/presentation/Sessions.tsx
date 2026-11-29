import { LogOut, RefreshCw } from "lucide-react";
import { type JSX, useEffect, useRef } from "react";
import { useSessionVerifying } from "../application/accountSession";
import { useSessionManagement } from "../application/sessionManagement";
import { Badge } from "../components/ui/badge";
import { Button } from "../components/ui/button";
import { authenticationMessage } from "../infrastructure/authentication";
import {
	isSessionUnavailable,
	type SessionChange,
} from "../infrastructure/sessions";
import { cn } from "../lib/utils";
import {
	LoadingNotice,
	LoadMoreButton,
	QueryErrorAlert,
	Spinner,
	StatusNotice,
} from "./shared/Feedback";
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

const connectionError = "Check your connection and try again.";

export function Sessions(): JSX.Element {
	const { sessions, draft, update, locked, select, confirm, cancel, retry } =
		useSessionManagement();
	const verifying = useSessionVerifying();
	const openerRef = useRef<HTMLElement | null>(null);
	const cancelRef = useRef<HTMLButtonElement | null>(null);
	const rotateRef = useRef<HTMLButtonElement | null>(null);
	const rows = sessions.data?.pages.flat();

	function beginChange(change: SessionChange): void {
		openerRef.current =
			document.activeElement instanceof HTMLElement
				? document.activeElement
				: null;
		select(change);
	}

	useEffect(() => {
		if (draft && !verifying) {
			cancelRef.current?.focus({ preventScroll: true });
		}
	}, [draft, verifying]);

	useEffect(() => {
		if (draft || update.isPending || verifying || !openerRef.current) return;
		const opener = openerRef.current;
		openerRef.current = null;
		if (
			document.activeElement !== document.body &&
			document.activeElement !== null
		) {
			return;
		}
		if (opener.isConnected && !opener.matches(":disabled")) {
			opener.focus({ preventScroll: true });
		} else if (
			rotateRef.current?.isConnected &&
			!rotateRef.current.matches(":disabled")
		) {
			rotateRef.current.focus({ preventScroll: true });
		}
	}, [draft, update.isPending, verifying]);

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
			{draft && (
				<fieldset
					aria-label="Confirm session change"
					className={cn(
						"space-y-3 rounded-lg border p-4",
						draft.kind === "rotate"
							? "border-border bg-muted/40"
							: "border-destructive-border bg-destructive-subtle",
					)}
					onKeyDown={(event) => {
						if (event.key === "Escape" && !update.isPending) {
							event.preventDefault();
							cancel();
						}
					}}
				>
					<p className="text-sm text-foreground">{details(draft)}</p>
					<div className="flex flex-wrap items-center gap-2">
						<Button
							size="sm"
							variant={draft.kind === "rotate" ? "default" : "destructive"}
							disabled={update.isPending}
							onClick={confirm}
						>
							{update.isPending && <Spinner />}
							Confirm {draft.kind === "rotate" ? "rotation" : "revocation"}
						</Button>
						<Button
							ref={cancelRef}
							size="sm"
							variant="outline"
							className="bg-background"
							disabled={update.isPending}
							onClick={cancel}
						>
							Cancel
						</Button>
					</div>
				</fieldset>
			)}
			{update.isError && (
				<QueryErrorAlert
					title="Session change not confirmed"
					message={authenticationMessage(update.error, connectionError)}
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
			{sessions.isPending && <LoadingNotice text="Loading sessions…" />}
			{sessions.isError && (
				<QueryErrorAlert
					title={
						sessions.isFetchNextPageError
							? "Could not load more sessions"
							: "Could not load sessions"
					}
					message={authenticationMessage(sessions.error, connectionError)}
					retrying={sessions.isFetching}
					onRetry={retry}
				/>
			)}
			{rows && !isSessionUnavailable(sessions.error) && (
				<div className="flex flex-col gap-4">
					{rows.length === 0 ? (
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
					)}
					{sessions.hasNextPage && !sessions.isFetchNextPageError && (
						<LoadMoreButton
							label="Load more sessions"
							loading={sessions.isFetchingNextPage}
							disabled={sessions.isFetching || locked}
							onClick={() => void sessions.fetchNextPage()}
						/>
					)}
				</div>
			)}
		</section>
	);
}
