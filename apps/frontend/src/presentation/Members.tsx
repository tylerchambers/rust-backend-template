import { type DataColumn, DataTable } from "@repo/ui/components/data-table";
import { StatusNotice } from "@repo/ui/components/feedback";
import { PageSection, SectionHeader } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { useInfiniteQuery } from "@tanstack/react-query";
import { type JSX, type RefObject, useMemo, useRef, useState } from "react";
import { useAccountSession } from "../application/accountSession";
import { useBackend } from "../application/backend";
import {
	type MemberChange,
	useChangeMember,
} from "../application/teamManagement";
import type { Member } from "../domain/team";
import { roleLabel } from "../domain/workspace";
import { memberList } from "../infrastructure/members";
import { isWorkspaceUnavailableToUser } from "../infrastructure/workspaceResponse";
import { ConfirmAction } from "./ConfirmAction";
import { PagedQuery } from "./shared/PagedQuery";
import { RoleBadge } from "./shared/StatusBadge";
import { ResetWorkBinding } from "./WorkPolicy";

type Props = { organizationId: string; isAdmin: boolean; canLeave: boolean };

function MemberActions({
	organizationId,
	member,
	onSuccess,
	fallbackFocusRef,
}: {
	organizationId: string;
	member: Member;
	onSuccess: (notice: string) => void;
	fallbackFocusRef: RefObject<HTMLElement | null>;
}): JSX.Element {
	const { account } = useAccountSession();
	const changeMember = useChangeMember(organizationId, member.userId);
	const [draft, setDraft] = useState<MemberChange | null>(null);
	const label = member.email ?? "this member";
	const nextIsAdmin = !member.isAdmin;
	const isSelf = member.userId === account.id;
	const activeDraft =
		draft &&
		(draft.action === "remove_member" || draft.isAdmin !== member.isAdmin)
			? draft
			: null;

	return (
		<>
			<div className="inline-flex items-center gap-2">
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
				{!isSelf && (
					<Button
						variant="destructiveGhost"
						size="sm"
						aria-label={`Remove member ${label}`}
						onClick={() => setDraft({ action: "remove_member" })}
					>
						Remove
					</Button>
				)}
			</div>
			{activeDraft && (
				<ConfirmAction
					fallbackFocusRef={fallbackFocusRef}
					destructive={activeDraft.action === "remove_member"}
					label={
						activeDraft.action === "change_role"
							? "Change role"
							: "Remove member"
					}
					description={
						activeDraft.action === "change_role"
							? `Change ${label} from ${roleLabel(member.isAdmin)} to ${roleLabel(activeDraft.isAdmin)}? This signs ${isSelf ? "you" : "them"} out of all sessions.`
							: `Remove ${label} from this organization? They will lose access to its projects.`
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

function OrganizationMembers({
	organizationId,
	isAdmin,
	canLeave,
}: Props): JSX.Element {
	const client = useBackend();
	const { account } = useAccountSession();
	const members = useInfiniteQuery(memberList(client, organizationId, isAdmin));
	const [notice, setNotice] = useState("");
	const section = useRef<HTMLElement>(null);
	const columns = useMemo<DataColumn<Member>[]>(() => {
		const identity: DataColumn<Member> = {
			id: "member",
			header: "Member",
			meta: { kind: "primary", headerClassName: "min-w-36" },
			cell: ({ row: { original: member } }) =>
				member.email ??
				(member.userId === account.id ? "You" : "Organization member"),
		};
		const role: DataColumn<Member> = {
			accessorKey: "isAdmin",
			header: "Role",
			meta: { mobileLabel: "Role", headerClassName: "sm:w-28" },
			cell: ({ row }) => <RoleBadge isAdmin={row.original.isAdmin} />,
		};
		if (!isAdmin) return [identity, role];
		return [
			identity,
			role,
			{
				id: "actions",
				header: "Actions",
				meta: { kind: "actions" },
				cell: ({ row: { original: member } }) =>
					members.isSuccess ? (
						<>
							<ResetWorkBinding
								organizationId={organizationId}
								userId={member.userId}
								label={member.email ?? "member"}
							/>
							{(member.userId !== account.id || canLeave) && (
								<MemberActions
									organizationId={organizationId}
									member={member}
									onSuccess={setNotice}
									fallbackFocusRef={section}
								/>
							)}
						</>
					) : null,
			},
		];
	}, [account.id, canLeave, isAdmin, members.isSuccess, organizationId]);

	return (
		<PageSection
			ref={section}
			tabIndex={-1}
			aria-label="Organization members"
			aria-busy={members.isFetching}
		>
			<SectionHeader title="Members" />
			{notice && !isWorkspaceUnavailableToUser(members.error) && (
				<StatusNotice message={notice} />
			)}
			<PagedQuery
				query={members}
				errorTitle="Could not load members"
				loadMoreErrorTitle="Could not load more members"
				loadingText="Loading members…"
				loadMoreLabel="Load more members"
			>
				{(rows) => (
					<DataTable
						data={rows}
						columns={columns}
						getRowId={(member) => member.userId}
						label="Members"
						empty="No organization members."
						narrowLayout={isAdmin ? "stacked" : "table"}
					/>
				)}
			</PagedQuery>
		</PageSection>
	);
}

export function Members({
	organizationId,
	isAdmin,
	canLeave,
}: Props): JSX.Element {
	return (
		<OrganizationMembers
			key={`${organizationId}:${isAdmin}`}
			organizationId={organizationId}
			isAdmin={isAdmin}
			canLeave={canLeave}
		/>
	);
}
