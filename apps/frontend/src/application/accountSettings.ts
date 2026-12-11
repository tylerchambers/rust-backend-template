import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef } from "react";
import type {
	DeletionBlocker,
	EmailChangeProof,
} from "../infrastructure/authentication";
import { organizationDetailKey } from "../infrastructure/organizations";
import { sessionChangeKey } from "../infrastructure/sessions";
import { AuthenticationError } from "../infrastructure/workspaceResponse";
import { useAccountSession } from "./accountSession";
import { useAuthentication, useBackend, useSessionNotifier } from "./backend";
import { useEmailChangeLink } from "./emailChangeLink";
import {
	applyOrganizationChange,
	refreshAfterMembershipLoss,
} from "./organizationLifecycle";

const emailChangeKey = ["workspace", "email-change"] as const;

function useAccountGuard() {
	const notifier = useSessionNotifier();
	const { account, recheck } = useAccountSession();
	async function checkAccount(): Promise<void> {
		const current = await recheck();
		if (!current || current.id !== account.id) {
			throw new AuthenticationError(
				"Your session has changed. Review your account before continuing.",
			);
		}
	}
	async function refreshSession(): Promise<void> {
		// A lost response can still mean the address changed or the account was deleted.
		notifier.notify();
		await recheck();
	}
	return { account, checkAccount, refreshSession };
}

export function useAccountSettings() {
	const authentication = useAuthentication();
	const { account, checkAccount, refreshSession } = useAccountGuard();
	const client = useQueryClient();
	const changeState = useQuery({
		queryKey: emailChangeKey,
		queryFn: ({ signal }) => authentication.pendingEmailChange(signal),
		gcTime: 0,
		refetchInterval: ({ state }) =>
			state.data && !state.error
				? Math.max(1000, Date.parse(state.data.expiresAt) - Date.now())
				: false,
	});
	const refreshChange = () =>
		client.invalidateQueries({ queryKey: emailChangeKey, exact: true });

	const request = useMutation({
		mutationFn: async ({
			email,
			captchaToken,
		}: {
			email: string;
			captchaToken: string;
		}) => {
			await checkAccount();
			await authentication.requestEmailChange(email, captchaToken);
		},
		// A conflicting tab or a lost response may have already created a proof.
		onSettled: refreshChange,
		gcTime: 0,
	});
	const confirming = useRef(false);
	const confirm = useMutation({
		mutationKey: sessionChangeKey,
		mutationFn: (proof: EmailChangeProof) =>
			authentication.confirmEmailChange(proof),
		onSettled: async () => {
			await refreshSession();
			confirming.current = false;
		},
		gcTime: 0,
	});
	function submitProof(proof: EmailChangeProof): void {
		if (confirming.current) return;
		confirming.current = true;
		request.reset();
		confirm.mutate(proof, { onSuccess: () => confirm.reset() });
	}
	useEmailChangeLink((token) => submitProof({ token }));
	return { account, changeState, request, confirm, submitProof };
}

export function useAccountDeletion() {
	const authentication = useAuthentication();
	const backend = useBackend();
	const cache = useQueryClient();
	const { account, checkAccount, refreshSession } = useAccountGuard();
	const blockers = useQuery({
		queryKey: ["workspace", "account-deletion-blockers"],
		queryFn: ({ signal }) => authentication.deletionBlockers(signal),
		gcTime: 0,
		refetchOnMount: "always",
	});
	async function deleteOrganization(blocker: DeletionBlocker): Promise<void> {
		await checkAccount();
		try {
			await authentication.deleteBlockingOrganization(blocker);
			cache.removeQueries({ queryKey: organizationDetailKey(blocker.id) });
			await refreshAfterMembershipLoss(cache, blocker.id);
		} finally {
			await blockers.refetch();
		}
	}
	async function restoreOrganization(id: string): Promise<void> {
		await checkAccount();
		try {
			await applyOrganizationChange(backend, cache, id, { kind: "restore" });
		} finally {
			await blockers.refetch();
		}
	}
	async function deleteAccount(): Promise<void> {
		await checkAccount();
		try {
			await authentication.deleteAccount();
		} catch (error) {
			await blockers.refetch();
			throw error;
		} finally {
			await refreshSession();
		}
	}
	return {
		account,
		blockers,
		deleteOrganization,
		restoreOrganization,
		deleteAccount,
	};
}
