import { useMutation } from "@tanstack/react-query";
import { AuthenticationError } from "../infrastructure/authentication";
import { sessionChangeKey } from "../infrastructure/sessions";
import { useAccountSession } from "./accountSession";
import { useAuthentication, useSessionNotifier } from "./backend";

export function useAccountSettings() {
	const authentication = useAuthentication();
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
	async function recheckAfterSignOut(): Promise<void> {
		// A lost response can still mean the server retired all credentials.
		notifier.notify();
		await recheck();
	}
	const request = useMutation({
		mutationFn: async (email: string) => {
			await checkAccount();
			await authentication.requestEmailChange(email);
		},
		retry: false,
		gcTime: 0,
		networkMode: "always",
	});
	const confirm = useMutation({
		mutationKey: sessionChangeKey,
		mutationFn: (proof: string) => authentication.confirmEmailChange(proof),
		onSettled: recheckAfterSignOut,
		retry: false,
		gcTime: 0,
		networkMode: "always",
	});
	async function deleteAccount(): Promise<void> {
		await checkAccount();
		try {
			await authentication.deleteAccount();
		} finally {
			await recheckAfterSignOut();
		}
	}
	return { account, request, confirm, deleteAccount };
}
