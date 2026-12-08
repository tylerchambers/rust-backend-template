import {
	useInfiniteQuery,
	useMutation,
	useQueryClient,
} from "@tanstack/react-query";
import {
	changeSession,
	type SessionChange,
	sessionChangeKey,
	sessionList,
} from "../infrastructure/sessions";
import { useAccountSession } from "./accountSession";
import { useBackend, useSessionNotifier } from "./backend";

export function useSessionManagement() {
	const client = useBackend();
	const sessionNotifier = useSessionNotifier();
	const cache = useQueryClient();
	const { account, recheck } = useAccountSession();
	const options = sessionList(client);
	const sessions = useInfiniteQuery(options);
	const update = useMutation({
		mutationKey: sessionChangeKey,
		mutationFn: (change: SessionChange) => changeSession(client, change),
		retry: false,
		networkMode: "always",
		onSettled: async () => {
			// Even a lost response may have rotated or revoked this browser’s session.
			sessionNotifier.notify();
			const current = await recheck();
			if (current && current.id === account.id) {
				await cache.invalidateQueries({
					queryKey: options.queryKey,
					exact: true,
				});
			}
		},
	});
	return { sessions, update };
}
