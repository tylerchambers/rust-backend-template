import { useInfiniteQuery } from "@tanstack/react-query";
import { type JSX, useState } from "react";
import { useBackend } from "../application/backend";
import { useDeclineInvitation } from "../application/teamManagement";
import { Button } from "../components/ui/button";
import { roleLabel } from "../domain/workspace";
import { receivedInvitations } from "../infrastructure/invitations";
import { ConfirmAction } from "./ConfirmAction";
import { PagedQuery } from "./shared/PagedQuery";
import { SectionHeader } from "./shared/PageHeader";

export function RecipientInvitations(): JSX.Element {
	const inbox = useInfiniteQuery(receivedInvitations(useBackend()));
	const decline = useDeclineInvitation();
	const [selectedId, setSelectedId] = useState<string | null>(null);
	return (
		<section
			aria-label="Received invitations"
			aria-busy={inbox.isFetching}
			className="space-y-4"
		>
			<SectionHeader
				title="Received invitations"
				description="To accept an invitation, use the link sent to your email address."
			/>
			<PagedQuery
				query={inbox}
				errorTitle="Could not load invitations"
				loadingText="Loading invitations…"
				loadMoreLabel="Load more invitations"
			>
				{(offers) => {
					const selected = offers.find((offer) => offer.id === selectedId);
					return (
						<>
							{offers.length === 0 ? (
								<p className="text-sm text-muted-foreground">
									No pending invitations.
								</p>
							) : (
								<ul className="divide-y">
									{offers.map((offer) => (
										<li
											key={offer.id}
											className="flex items-center justify-between gap-3 py-2"
										>
											<div>
												<span className="font-medium">
													{offer.organizationName}
												</span>
												<p className="text-sm text-muted-foreground">
													{roleLabel(offer.isAdmin)} · Expires{" "}
													<time dateTime={offer.expiresAt}>
														{new Date(offer.expiresAt).toLocaleString()}
													</time>
												</p>
											</div>
											<Button
												variant="destructiveGhost"
												size="sm"
												disabled={!inbox.isSuccess}
												aria-label={`Decline invitation from ${offer.organizationName}`}
												onClick={() => setSelectedId(offer.id)}
											>
												Decline
											</Button>
										</li>
									))}
								</ul>
							)}
							{selected && inbox.isSuccess && (
								<ConfirmAction
									key={selected.id}
									destructive
									label="Decline invitation"
									description={`Decline the ${roleLabel(selected.isAdmin)} invitation from ${selected.organizationName}? You will not be able to accept it later.`}
									submit={() => decline(selected.id, selected.organizationId)}
									onCancel={() => setSelectedId(null)}
									onSuccess={() => setSelectedId(null)}
								/>
							)}
						</>
					);
				}}
			</PagedQuery>
		</section>
	);
}
