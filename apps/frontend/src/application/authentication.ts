import { useMutation, useQuery } from "@tanstack/react-query";
import { useCallback, useEffect } from "react";
import {
	type Account,
	identityQueryKey,
} from "../infrastructure/authentication";
import { useAuthentication, useSessionNotifier } from "./backend";

export function useIdentity() {
	const authentication = useAuthentication();
	const sessionNotifier = useSessionNotifier();
	const identity = useQuery({
		queryKey: identityQueryKey,
		queryFn: ({ signal }) => authentication.currentAccount(signal),
		retry: false,
		staleTime: 0,
		gcTime: 0,
		refetchOnMount: "always",
		refetchOnWindowFocus: false,
		networkMode: "always",
	});
	const { refetch } = identity;
	// Cancel any pre-switch identity fetch when returning focus or receiving a cross-tab signal.
	useEffect(() => {
		const check = (): void => {
			void refetch();
		};
		const onVisibilityChange = (): void => {
			if (document.visibilityState === "visible") check();
		};
		window.addEventListener("focus", check);
		document.addEventListener("visibilitychange", onVisibilityChange);
		const unsubscribe = sessionNotifier.subscribe(check);
		return () => {
			window.removeEventListener("focus", check);
			document.removeEventListener("visibilitychange", onVisibilityChange);
			unsubscribe();
		};
	}, [refetch, sessionNotifier]);
	const recheck = useCallback(async (): Promise<Account | null | undefined> => {
		const result = await refetch();
		return result.isError ? undefined : result.data;
	}, [refetch]);
	return { identity, recheck };
}

export function useSignInLink(checking: boolean) {
	const authentication = useAuthentication();
	const request = useMutation({
		mutationFn: (email: string) => authentication.requestLink(email),
		retry: false,
		gcTime: 0,
		networkMode: "always",
	});
	function requestLink(email: string): void {
		const trimmed = email.trim();
		if (!checking && !request.isPending && trimmed) request.mutate(trimmed);
	}
	return { request, requestLink };
}
