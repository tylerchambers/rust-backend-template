import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { type JSX, useRef, useState } from "react";
import { useAccountSession } from "../application/accountSession";
import { useBackend } from "../application/backend";
import { respondToInvitation } from "../application/teamManagement";
import { Button } from "../components/ui/button";
import {
	Table,
	TableBody,
	TableCell,
	TableHead,
	TableHeader,
	TableRow,
} from "../components/ui/table";
import { roleLabel } from "../domain/workspace";
import { receivedInvitations } from "../infrastructure/invitations";
import { ConfirmAction } from "./ConfirmAction";
import { PagedQuery } from "./shared/PagedQuery";
import { PageHeader } from "./shared/PageHeader";
import { RoleBadge } from "./shared/StatusBadge";

export function RecipientInvitations(): JSX.Element {
	const client = useBackend();
	const cache = useQueryClient();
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
	return (
		<section
			ref={section}
			tabIndex={-1}
			aria-label="Pending invitations"
			aria-busy={inbox.isFetching}
			className="space-y-4"
		>
			<PageHeader
				title="Invites"
				description="Choose whether to join each organization."
			/>
			{joined && (
				<p role="status" className="text-sm">
					You joined{" "}
					<Link
						to="/organizations/$organizationId"
						params={{ organizationId: joined.id }}
						className="font-medium underline underline-offset-4"
					>
						{joined.name}
					</Link>
					.
				</p>
			)}
			<PagedQuery
				query={inbox}
				errorTitle="Could not load invitations"
				loadMoreErrorTitle="Could not load more invitations"
				loadingText="Loading invitations…"
				loadMoreLabel="Load more invitations"
			>
				{(offers) => {
					const selected = offers.find((offer) => offer.id === selection?.id);
					return (
						<>
							<Table aria-label="Invites">
								<TableHeader>
									<TableRow>
										<TableHead scope="col">Organization</TableHead>
										<TableHead scope="col">Invited by</TableHead>
										<TableHead scope="col">Role</TableHead>
										<TableHead scope="col">Expires</TableHead>
										<TableHead scope="col" className="text-right">
											Actions
										</TableHead>
									</TableRow>
								</TableHeader>
								<TableBody>
									{offers.length === 0 && (
										<TableRow>
											<TableCell
												colSpan={5}
												className="py-8 text-center text-muted-foreground"
											>
												No pending invitations.
											</TableCell>
										</TableRow>
									)}
									{offers.map((offer) => (
										<TableRow key={offer.id}>
											<TableCell className="font-medium">
												{offer.organizationName}
											</TableCell>
											<TableCell>{offer.inviterName}</TableCell>
											<TableCell>
												<RoleBadge isAdmin={offer.isAdmin} />
											</TableCell>
											<TableCell className="whitespace-nowrap text-xs text-muted-foreground tabular-nums">
												<time dateTime={offer.expiresAt}>
													{new Date(offer.expiresAt).toLocaleString()}
												</time>
											</TableCell>
											<TableCell className="text-right">
												<div className="inline-flex items-center gap-1">
													<Button
														size="sm"
														disabled={!inbox.isSuccess}
														aria-label={`Accept invitation from ${offer.organizationName}`}
														onClick={() =>
															setSelection({ id: offer.id, action: "join" })
														}
													>
														Accept
													</Button>
													<Button
														variant="destructiveGhost"
														size="sm"
														disabled={!inbox.isSuccess}
														aria-label={`Decline invitation from ${offer.organizationName}`}
														onClick={() =>
															setSelection({ id: offer.id, action: "decline" })
														}
													>
														Decline
													</Button>
												</div>
											</TableCell>
										</TableRow>
									))}
								</TableBody>
							</Table>
							{selection && selected && inbox.isSuccess && (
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
									submit={() =>
										respondToInvitation(
											client,
											cache,
											selection.action,
											selected,
										)
									}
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
		</section>
	);
}
