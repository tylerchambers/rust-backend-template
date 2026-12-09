import { type DataColumn, DataTable } from "@repo/ui/components/data-table";
import { StatusNotice } from "@repo/ui/components/feedback";
import { PageSection, SectionHeader } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { UserPlus } from "lucide-react";
import { type JSX, useMemo, useRef, useState } from "react";
import { useBackend } from "../application/backend";
import { useInvitationManagement } from "../application/teamManagement";
import { canRevokeInvitation } from "../domain/team";
import { roleLabel } from "../domain/workspace";
import { invitationList } from "../infrastructure/invitations";
import { isWorkspaceUnavailableToUser } from "../infrastructure/workspaceResponse";
import { ConfirmAction } from "./ConfirmAction";
import { PagedQuery } from "./shared/PagedQuery";
import { InvitationStatusBadge, RoleBadge } from "./shared/StatusBadge";

export function Invitations({
	organizationId,
}: {
	organizationId: string;
}): JSX.Element {
	const history = useInfiniteQuery(
		invitationList(useBackend(), organizationId),
	);
	const { revoke } = useInvitationManagement(organizationId);
	const [selectedId, setSelectedId] = useState<string | null>(null);
	const [notice, setNotice] = useState("");
	const section = useRef<HTMLElement>(null);
	type Invitation = NonNullable<typeof history.data>["pages"][number][number];
	const columns = useMemo<DataColumn<Invitation>[]>(
		() => [
			{
				accessorKey: "email",
				header: "Recipient",
				meta: { kind: "primary", headerClassName: "min-w-36" },
			},
			{
				accessorKey: "isAdmin",
				header: "Role",
				meta: { mobileLabel: "Role", headerClassName: "w-24" },
				cell: ({ row }) => <RoleBadge isAdmin={row.original.isAdmin} />,
			},
			{
				accessorKey: "status",
				header: "Status",
				meta: { mobileLabel: "Status", headerClassName: "w-28" },
				cell: ({ row }) => (
					<InvitationStatusBadge status={row.original.status} />
				),
			},
			{
				accessorKey: "expiresAt",
				header: "Expires",
				meta: { kind: "numeric", mobileLabel: "Expires" },
				cell: ({ row: { original: invite } }) => (
					<time dateTime={invite.expiresAt}>
						{new Date(invite.expiresAt).toLocaleString()}
					</time>
				),
			},
			{
				id: "actions",
				header: "Actions",
				meta: { kind: "actions" },
				cell: ({ row: { original: invite } }) =>
					history.isSuccess && canRevokeInvitation(invite.status) ? (
						<Button
							variant="destructiveGhost"
							size="sm"
							aria-label={`Revoke invitation for ${invite.email}`}
							onClick={() => {
								setNotice("");
								setSelectedId(invite.id);
							}}
						>
							Revoke
						</Button>
					) : null,
			},
		],
		[history.isSuccess],
	);

	return (
		<PageSection
			ref={section}
			tabIndex={-1}
			aria-label="Invitation history"
			aria-busy={history.isFetching}
		>
			<SectionHeader
				title="Invitations"
				actions={
					<Button asChild>
						<Link
							to="/organizations/$organizationId/invitations/new"
							params={{ organizationId }}
						>
							<UserPlus aria-hidden="true" />
							Invite member
						</Link>
					</Button>
				}
			/>
			{notice && !isWorkspaceUnavailableToUser(history.error) && (
				<StatusNotice message={notice} />
			)}
			<PagedQuery
				query={history}
				errorTitle="Could not load invitations"
				loadMoreErrorTitle="Could not load more invitations"
				loadingText="Loading invitations…"
				loadMoreLabel="Load more invitations"
			>
				{(rows) => {
					const selected =
						selectedId === null
							? undefined
							: rows.find(
									(row) =>
										row.id === selectedId && canRevokeInvitation(row.status),
								);
					return (
						<>
							<DataTable
								data={rows}
								columns={columns}
								getRowId={(invite) => invite.id}
								label="Invitations"
								empty="No invitations yet."
								narrowLayout="stacked"
							/>
							{history.isSuccess && selected && (
								<ConfirmAction
									key={selected.id}
									fallbackFocusRef={section}
									destructive
									label="Revoke invitation"
									description={`Revoke the ${roleLabel(selected.isAdmin)} invitation for ${selected.email}?`}
									submit={() => revoke(selected.id)}
									onCancel={() => setSelectedId(null)}
									onSuccess={() => {
										setNotice(`Invitation for ${selected.email} revoked.`);
										setSelectedId(null);
									}}
								/>
							)}
						</>
					);
				}}
			</PagedQuery>
		</PageSection>
	);
}
