import { useInfiniteQuery } from "@tanstack/react-query";
import { type JSX, useState } from "react";
import { useAccountSession } from "../application/accountSession";
import { useBackend } from "../application/backend";
import {
	type MemberChange,
	useChangeMember,
} from "../application/teamManagement";
import { Button } from "../components/ui/button";
import {
	Table,
	TableBody,
	TableCell,
	TableHead,
	TableHeader,
	TableRow,
} from "../components/ui/table";
import { hasMultipleAdmins, type Member } from "../domain/team";
import { roleLabel } from "../domain/workspace";
import { memberList } from "../infrastructure/members";
import {
	isWorkspaceUnavailableToUser,
	workspaceError,
} from "../infrastructure/workspaceResponse";
import { ConfirmAction } from "./ConfirmAction";
import {
	LoadingNotice,
	LoadMoreButton,
	QueryErrorAlert,
	StatusNotice,
} from "./shared/Feedback";
import { SectionHeader } from "./shared/PageHeader";
import { RoleBadge } from "./shared/StatusBadge";

type Props = { organizationId: string; isAdmin: boolean };

function MemberActions({
	organizationId,
	member,
	onSuccess,
}: {
	organizationId: string;
	member: Member;
	onSuccess: (notice: string) => void;
}): JSX.Element {
	const { account } = useAccountSession();
	const changeMember = useChangeMember(organizationId, member.userId);
	const [draft, setDraft] = useState<MemberChange | null>(null);
	const label = member.email ?? member.userId;
	const nextIsAdmin = !member.isAdmin;
	const isSelf = member.userId === account.id;
	const activeDraft =
		draft &&
		(draft.action === "remove_member" || draft.isAdmin !== member.isAdmin)
			? draft
			: null;

	return (
		<>
			<div className="flex flex-wrap items-center gap-2">
				<Button
					variant="outline"
					size="sm"
					aria-label={
						nextIsAdmin ? `Make ${label} an admin` : `Make ${label} a member`
					}
					onClick={() =>
						setDraft({ action: "change_role", isAdmin: nextIsAdmin })
					}
				>
					{nextIsAdmin ? "Make admin" : "Make member"}
				</Button>
				<Button
					variant="destructiveGhost"
					size="sm"
					aria-label={`Remove member ${label}`}
					onClick={() => setDraft({ action: "remove_member" })}
				>
					Remove member
				</Button>
			</div>
			{activeDraft && (
				<ConfirmAction
					destructive={activeDraft.action === "remove_member"}
					label={
						activeDraft.action === "change_role"
							? "Change role"
							: "Remove member"
					}
					description={
						activeDraft.action === "change_role"
							? `Change ${label} from ${roleLabel(member.isAdmin)} to ${roleLabel(activeDraft.isAdmin)}? This signs ${isSelf ? "you" : "them"} out of all sessions.`
							: `Remove ${label} from this organization? ${isSelf ? "You" : "They"} will lose access to its projects.`
					}
					submit={() => changeMember(activeDraft)}
					onSuccess={() => {
						onSuccess(
							activeDraft.action === "change_role"
								? `Changed the role for ${label} to ${roleLabel(activeDraft.isAdmin)}.`
								: `Removed ${label}.`,
						);
						setDraft(null);
					}}
					onCancel={() => setDraft(null)}
				/>
			)}
		</>
	);
}

function OrganizationMembers({ organizationId, isAdmin }: Props): JSX.Element {
	const client = useBackend();
	const members = useInfiniteQuery(memberList(client, organizationId, isAdmin));
	const [notice, setNotice] = useState("");
	const rows = members.data?.pages.flat();
	const multipleAdmins = rows !== undefined && hasMultipleAdmins(rows);

	return (
		<section
			aria-label="Organization members"
			aria-busy={members.isFetching}
			className="space-y-4"
		>
			<SectionHeader title="Members" />
			{notice && !isWorkspaceUnavailableToUser(members.error) && (
				<StatusNotice message={notice} />
			)}
			{members.isPending && <LoadingNotice text="Loading members…" />}
			{members.isError && (
				<QueryErrorAlert
					title={
						members.isFetchNextPageError
							? "Could not load more members"
							: "Could not load members"
					}
					message={workspaceError(members.error)}
					retrying={members.isFetching}
					onRetry={() => {
						if (members.isFetchNextPageError) void members.fetchNextPage();
						else void members.refetch();
					}}
				/>
			)}
			{rows && !isWorkspaceUnavailableToUser(members.error) && (
				<div className="flex flex-col gap-4">
					<Table aria-label="Members">
						<TableHeader>
							<TableRow>
								<TableHead scope="col">Member</TableHead>
								<TableHead scope="col" className="w-28">
									Role
								</TableHead>
								{isAdmin && <TableHead scope="col">Actions</TableHead>}
							</TableRow>
						</TableHeader>
						<TableBody>
							{rows.length === 0 && (
								<TableRow>
									<TableCell
										colSpan={isAdmin ? 3 : 2}
										className="py-8 text-center text-muted-foreground"
									>
										No organization members.
									</TableCell>
								</TableRow>
							)}
							{rows.map((member) => {
								const protectedAdmin = member.isAdmin && !multipleAdmins;
								return (
									<TableRow key={member.userId}>
										<TableCell>
											<div className="space-y-0.5">
												<p
													className={
														member.email
															? "font-medium text-foreground"
															: "font-mono text-xs font-medium text-foreground"
													}
												>
													{member.email ?? member.userId}
												</p>
												{member.email && (
													<p className="font-mono text-xs text-muted-foreground">
														{member.userId}
													</p>
												)}
											</div>
										</TableCell>
										<TableCell>
											<RoleBadge isAdmin={member.isAdmin} />
										</TableCell>
										{isAdmin && (
											<TableCell>
												{members.isSuccess && !protectedAdmin && (
													<MemberActions
														organizationId={organizationId}
														member={member}
														onSuccess={setNotice}
													/>
												)}
												{protectedAdmin && (
													<p className="text-xs text-muted-foreground">
														{members.hasNextPage
															? "Load more members to check for another admin."
															: "The organization must keep at least one admin."}
													</p>
												)}
											</TableCell>
										)}
									</TableRow>
								);
							})}
						</TableBody>
					</Table>
					{members.hasNextPage && !members.isFetchNextPageError && (
						<LoadMoreButton
							label="Load more members"
							loading={members.isFetchingNextPage}
							disabled={members.isFetching}
							onClick={() => void members.fetchNextPage()}
						/>
					)}
				</div>
			)}
		</section>
	);
}

export function Members({ organizationId, isAdmin }: Props): JSX.Element {
	return (
		<OrganizationMembers
			key={`${organizationId}:${isAdmin}`}
			organizationId={organizationId}
			isAdmin={isAdmin}
		/>
	);
}
