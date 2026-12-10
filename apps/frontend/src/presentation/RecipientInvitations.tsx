import { type DataColumn, DataTable } from "@repo/ui/components/data-table";
import { StatusNotice } from "@repo/ui/components/feedback";
import { PageHeader, PageSection } from "@repo/ui/components/page-header";
import { Timestamp } from "@repo/ui/components/timestamp";
import { Button } from "@repo/ui/components/ui/button";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { type JSX, useMemo, useRef, useState } from "react";
import { useAccountSession } from "../application/accountSession";
import { useBackend } from "../application/backend";
import { useRespondToInvitation } from "../application/teamManagement";
import { roleLabel } from "../domain/workspace";
import { receivedInvitations } from "../infrastructure/invitations";
import { ConfirmAction } from "./ConfirmAction";
import { PagedQuery } from "./shared/PagedQuery";
import { RoleBadge } from "./shared/StatusBadge";

export function RecipientInvitations(): JSX.Element {
	const client = useBackend();
	const respond = useRespondToInvitation();
	const { account } = useAccountSession();
	const inbox = useInfiniteQuery(receivedInvitations(client, account.email));
	const section = useRef<HTMLElement>(null);
	const [joined, setJoined] = useState<{ id: string; name: string } | null>(
		null,
	);
	const [selection, setSelection] = useState<{
		id: string;
		action: "join" | "decline";
	} | null>(null);
	type Offer = NonNullable<typeof inbox.data>["pages"][number][number];
	const columns = useMemo<DataColumn<Offer>[]>(
		() => [
			{
				accessorKey: "organizationName",
				header: "Organization",
				meta: { kind: "primary" },
			},
			{
				accessorKey: "inviterName",
				header: "Invited by",
				meta: { mobileLabel: "Invited by", headerClassName: "min-w-36" },
			},
			{
				accessorKey: "isAdmin",
				header: "Role",
				meta: { mobileLabel: "Role" },
				cell: ({ row }) => <RoleBadge isAdmin={row.original.isAdmin} />,
			},
			{
				accessorKey: "expiresAt",
				header: "Expires",
				meta: { kind: "numeric", mobileLabel: "Expires" },
				cell: ({ row: { original: offer } }) => (
					<Timestamp value={offer.expiresAt} />
				),
			},
			{
				id: "actions",
				header: "Actions",
				meta: { kind: "actions" },
				cell: ({ row: { original: offer } }) => (
					<div className="inline-flex items-center gap-1">
						{offer.workSsoRequired ? (
							<Button asChild size="sm" variant="outline">
								<Link
									to="/organizations/$organizationId/sso"
									params={{ organizationId: offer.organizationId }}
								>
									Set up work SSO
								</Link>
							</Button>
						) : (
							<Button
								size="sm"
								disabled={!inbox.isSuccess}
								aria-label={`Accept invitation from ${offer.organizationName}`}
								onClick={() => setSelection({ id: offer.id, action: "join" })}
							>
								Accept
							</Button>
						)}
						<Button
							variant="destructiveGhost"
							size="sm"
							disabled={!inbox.isSuccess}
							aria-label={`Decline invitation from ${offer.organizationName}`}
							onClick={() => setSelection({ id: offer.id, action: "decline" })}
						>
							Decline
						</Button>
					</div>
				),
			},
		],
		[inbox.isSuccess],
	);

	return (
		<PageSection
			ref={section}
			tabIndex={-1}
			aria-label="Pending invitations"
			aria-busy={inbox.isFetching}
		>
			<PageHeader
				title="Invites"
				description="Choose whether to join each organization."
			/>
			{joined && (
				<StatusNotice
					message={
						<p className="wrap-anywhere">
							You joined{" "}
							<Link
								to="/organizations/$organizationId"
								params={{ organizationId: joined.id }}
								className="text-link"
							>
								{joined.name}
							</Link>
							.
						</p>
					}
				/>
			)}
			<PagedQuery
				query={inbox}
				errorTitle="Could not load invitations"
				loadMoreErrorTitle="Could not load more invitations"
				loadingText="Loading invitations…"
				loadMoreLabel="Load more invitations"
			>
				{(offers) => {
					const selected =
						selection && offers.find((offer) => offer.id === selection.id);
					return (
						<>
							<DataTable
								data={offers}
								columns={columns}
								getRowId={(offer) => offer.id}
								label="Invites"
								empty="No pending invitations."
								narrowLayout="stacked"
							/>
							{selection &&
								selected &&
								(selection.action !== "join" || !selected.workSsoRequired) &&
								inbox.isSuccess && (
									<ConfirmAction
										key={selected.id}
										fallbackFocusRef={section}
										destructive={selection.action === "decline"}
										label={
											selection.action === "join"
												? "Accept invitation"
												: "Decline invitation"
										}
										description={
											selection.action === "join"
												? `Join ${selected.organizationName} as ${roleLabel(selected.isAdmin)}?`
												: `Decline the invitation from ${selected.organizationName}? You will not be able to accept it later.`
										}
										submit={() => respond(selection.action, selected)}
										onCancel={() => setSelection(null)}
										onSuccess={() => {
											if (selection.action === "join") {
												setJoined({
													id: selected.organizationId,
													name: selected.organizationName,
												});
											}
											setSelection(null);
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
