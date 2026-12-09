import { type DataColumn, DataTable } from "@repo/ui/components/data-table";
import { QueryErrorAlert, StatusNotice } from "@repo/ui/components/feedback";
import { PageSection, SectionHeader } from "@repo/ui/components/page-header";
import { Badge } from "@repo/ui/components/ui/badge";
import { Button } from "@repo/ui/components/ui/button";
import { createContext, type JSX, useContext, useRef, useState } from "react";
import { useSessionManagement } from "../application/sessionManagement";
import {
	isSessionUnavailable,
	type SessionChange,
	type SessionSummary,
} from "../infrastructure/sessions";
import { workspaceError } from "../infrastructure/workspaceResponse";
import { ConfirmAction } from "./ConfirmAction";
import { PagedQuery } from "./shared/PagedQuery";

const countries = new Intl.DisplayNames(undefined, { type: "region" });

const SessionActions = createContext<{
	locked: boolean;
	beginChange: (change: SessionChange) => void;
} | null>(null);

function RevokeSession({ session }: { session: SessionSummary }): JSX.Element {
	const actions = useContext(SessionActions);
	if (!actions) throw new Error("RevokeSession requires SessionActions");
	return (
		<Button
			variant="destructiveGhost"
			size="sm"
			aria-label={
				session.isCurrent
					? "Revoke current session"
					: `Revoke session: ${session.deviceLabel}`
			}
			disabled={actions.locked}
			onClick={() =>
				actions.beginChange({
					kind: "revoke",
					id: session.id,
					isCurrent: session.isCurrent,
					deviceLabel: session.deviceLabel,
				})
			}
		>
			Revoke
		</Button>
	);
}

const columns: DataColumn<SessionSummary>[] = [
	{
		accessorKey: "deviceLabel",
		header: "Device",
		meta: { kind: "primary" },
		cell: ({ row: { original: session } }) => (
			<div className="flex flex-wrap items-center gap-2">
				<span className="wrap-anywhere">{session.deviceLabel}</span>
				{session.isCurrent && <Badge variant="success">Current session</Badge>}
			</div>
		),
	},
	{
		accessorKey: "countryCode",
		header: "Location",
		meta: { mobileLabel: "Location" },
		cell: ({ row: { original: session } }) => (
			<span>
				{session.countryCode
					? `Logged in from ${countries.of(session.countryCode)} (approximate)`
					: "Location unavailable"}
			</span>
		),
	},
	{
		accessorKey: "lastSeenAt",
		header: "Last active",
		meta: { kind: "numeric", mobileLabel: "Last active" },
		cell: ({ row: { original: session } }) => (
			<time dateTime={session.lastSeenAt}>
				{new Date(session.lastSeenAt).toLocaleString()}
			</time>
		),
	},
	{
		accessorKey: "expiresAt",
		header: "Expires",
		meta: { kind: "numeric", mobileLabel: "Expires" },
		cell: ({ row: { original: session } }) => (
			<time dateTime={session.expiresAt}>
				{new Date(session.expiresAt).toLocaleString()}
			</time>
		),
	},
	{
		id: "actions",
		header: "Actions",
		meta: { kind: "actions" },
		cell: ({ row }) => <RevokeSession session={row.original} />,
	},
];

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
		<PageSection
			aria-labelledby="sessions-title"
			aria-busy={sessions.isFetching}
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
				{(rows) => (
					<SessionActions.Provider value={{ locked, beginChange }}>
						<DataTable
							label="Active sessions"
							narrowLayout="stacked"
							columns={columns}
							data={rows}
							getRowId={(session) => session.id}
							empty="No active sessions."
						/>
					</SessionActions.Provider>
				)}
			</PagedQuery>
		</PageSection>
	);
}
