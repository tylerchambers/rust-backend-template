import {
	type QueryClient,
	type QueryKey,
	useQueryClient,
} from "@tanstack/react-query";
import type { CustomerClient } from "rust-backend-template-sdk";
import type { InvitationDraft } from "../domain/team";
import type { Account } from "../infrastructure/authentication";
import type { SessionNotifier, WriteHeaders } from "../infrastructure/browser";
import {
	acceptInvitation,
	createInvitation,
	declineInvitation,
	invitationListKey,
	receivedInvitationsKey,
	revokeInvitation,
} from "../infrastructure/invitations";
import {
	changeMemberRole,
	memberListKey,
	removeMember,
} from "../infrastructure/members";
import { notificationPrefix } from "../infrastructure/notifications";
import {
	organizationDetailKey,
	organizationListKey,
} from "../infrastructure/organizations";
import { useAccountSession } from "./accountSession";
import { useBackend, useSessionNotifier } from "./backend";

export type MemberChange =
	| { action: "change_role"; isAdmin: boolean }
	| { action: "remove_member" };

type MemberMutationContext = {
	client: CustomerClient;
	cache: QueryClient;
	accountId: string;
	organizationId: string;
	userId: string;
	recheck: () => Promise<Account | null | undefined>;
	sessionNotifier: SessionNotifier;
	header?: WriteHeaders;
};

export async function applyMemberChange(
	context: MemberMutationContext,
	change: MemberChange,
): Promise<void> {
	const {
		client,
		cache,
		accountId,
		organizationId,
		userId,
		recheck,
		sessionNotifier,
		header,
	} = context;
	const targetsSelf = userId === accountId;
	if (change.action === "change_role") {
		await changeMemberRole(
			client,
			organizationId,
			userId,
			change.isAdmin,
			header,
		);
		if (targetsSelf) {
			// Role changes retire all sessions for the affected user; recheck identity directly.
			sessionNotifier.notify();
			await recheck();
			return;
		}
		await Promise.all([
			cache.invalidateQueries({ queryKey: memberListKey(organizationId) }),
			cache.invalidateQueries({ queryKey: organizationListKey }),
			cache.invalidateQueries({
				queryKey: organizationDetailKey(organizationId),
			}),
		]);
		return;
	}
	await removeMember(client, organizationId, userId, header);
	await Promise.all([
		cache.invalidateQueries({ queryKey: memberListKey(organizationId) }),
		cache.invalidateQueries({ queryKey: invitationListKey(organizationId) }),
		cache.invalidateQueries({ queryKey: organizationListKey }),
		cache.invalidateQueries({
			queryKey: organizationDetailKey(organizationId),
		}),
	]);
}

export function useChangeMember(organizationId: string, userId: string) {
	const client = useBackend();
	const cache = useQueryClient();
	const sessionNotifier = useSessionNotifier();
	const { account, recheck } = useAccountSession();
	return (change: MemberChange): Promise<void> =>
		applyMemberChange(
			{
				client,
				cache,
				accountId: account.id,
				organizationId,
				userId,
				recheck,
				sessionNotifier,
			},
			change,
		);
}

export function useInvitationManagement(organizationId: string) {
	const client = useBackend();
	const cache = useQueryClient();
	const queryKey = invitationListKey(organizationId);
	async function refreshAfter(write: Promise<void>): Promise<void> {
		await write;
		await Promise.all([
			cache.invalidateQueries({ queryKey }),
			cache.invalidateQueries({ queryKey: receivedInvitationsKey }),
			cache.invalidateQueries({ queryKey: notificationPrefix }),
		]);
	}
	return {
		invite: (draft: InvitationDraft) =>
			refreshAfter(createInvitation(client, organizationId, draft)),
		revoke: (id: string) =>
			refreshAfter(revokeInvitation(client, organizationId, id)),
	};
}

export async function respondToInvitation(
	client: CustomerClient,
	cache: QueryClient,
	action: "join" | "decline",
	offer: { id: string; organizationId: string },
	header?: WriteHeaders,
): Promise<void> {
	try {
		await (action === "join" ? acceptInvitation : declineInvitation)(
			client,
			offer.id,
			header,
		);
	} finally {
		// A lost response can still mean the grant was consumed.
		const keys: QueryKey[] = [
			receivedInvitationsKey,
			notificationPrefix,
			invitationListKey(offer.organizationId),
		];
		if (action === "join") {
			keys.push(
				organizationListKey,
				organizationDetailKey(offer.organizationId),
				memberListKey(offer.organizationId),
			);
		}
		await Promise.all(
			keys.map((queryKey) => cache.invalidateQueries({ queryKey })),
		);
	}
}

export function useRespondToInvitation() {
	const client = useBackend();
	const cache = useQueryClient();
	return (
		action: "join" | "decline",
		offer: { id: string; organizationId: string },
	): Promise<void> => respondToInvitation(client, cache, action, offer);
}
