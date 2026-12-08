import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { UserPlus } from "lucide-react";
import { type JSX, useState } from "react";
import { useBackend } from "../application/backend";
import { useInvitationManagement } from "../application/teamManagement";
import { Button } from "../components/ui/button";
import {
	Table,
	TableBody,
	TableCell,
	TableHead,
	TableHeader,
	TableRow,
} from "../components/ui/table";
import { canRevokeInvitation } from "../domain/team";
import { roleLabel } from "../domain/workspace";
import { invitationList } from "../infrastructure/invitations";
import { isWorkspaceUnavailableToUser } from "../infrastructure/workspaceResponse";
import { ConfirmAction } from "./ConfirmAction";
import { StatusNotice } from "./shared/Feedback";
import { PagedQuery } from "./shared/PagedQuery";
import { SectionHeader } from "./shared/PageHeader";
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

	return (
		<section
			aria-label="Invitation history"
			aria-busy={history.isFetching}
			className="space-y-4"
		>
			<SectionHeader
				title="Invitations"
				actions={
					<Button asChild size="sm">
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
					const selected = rows.find(
						(row) => row.id === selectedId && canRevokeInvitation(row.status),
					);
					return (
						<>
							<Table aria-label="Invitations">
								<TableHeader>
									<TableRow>
										<TableHead scope="col">Recipient</TableHead>
										<TableHead scope="col" className="w-24">
											Role
										</TableHead>
										<TableHead scope="col" className="w-28">
											Status
										</TableHead>
										<TableHead scope="col">Expires</TableHead>
										<TableHead scope="col" className="w-24 text-right">
											Actions
										</TableHead>
									</TableRow>
								</TableHeader>
								<TableBody>
									{rows.length === 0 && (
										<TableRow>
											<TableCell
												colSpan={5}
												className="py-8 text-center text-muted-foreground"
											>
												No invitations yet.
											</TableCell>
										</TableRow>
									)}
									{rows.map((row) => (
										<TableRow key={row.id}>
											<TableCell className="font-medium">{row.email}</TableCell>
											<TableCell>
												<RoleBadge isAdmin={row.isAdmin} />
											</TableCell>
											<TableCell>
												<InvitationStatusBadge status={row.status} />
											</TableCell>
											<TableCell className="whitespace-nowrap text-xs text-muted-foreground tabular-nums">
												<time dateTime={row.expiresAt}>
													{new Date(row.expiresAt).toLocaleString()}
												</time>
											</TableCell>
											<TableCell className="text-right">
												{history.isSuccess &&
													canRevokeInvitation(row.status) && (
														<Button
															variant="destructiveGhost"
															size="sm"
															className="-mr-3"
															aria-label={`Revoke invitation for ${row.email}`}
															onClick={() => {
																setNotice("");
																setSelectedId(row.id);
															}}
														>
															Revoke
														</Button>
													)}
											</TableCell>
										</TableRow>
									))}
								</TableBody>
							</Table>
							{history.isSuccess && selected && (
								<ConfirmAction
									key={selected.id}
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
		</section>
	);
}
