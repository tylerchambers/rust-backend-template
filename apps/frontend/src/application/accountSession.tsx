import {
	type DefaultOptions,
	MutationCache,
	QueryCache,
	QueryClient,
	QueryClientProvider,
	useIsMutating,
	useMutation,
	useQueryClient,
} from "@tanstack/react-query";
import {
	createContext,
	type ReactNode,
	useContext,
	useEffect,
	useMemo,
	useRef,
	useState,
} from "react";
import {
	type Account,
	identityQueryKey,
} from "../infrastructure/authentication";
import {
	organizationDetailPrefix,
	organizationListKey,
} from "../infrastructure/organizations";
import { sessionChangeKey } from "../infrastructure/sessions";
import { isForbidden } from "../infrastructure/workspaceResponse";
import { useAuthentication, useSessionNotifier } from "./backend";

type AccountSession = {
	account: Account;
	recheck: () => Promise<Account | null | undefined>;
	invalidateIdentity: () => Promise<void>;
};
const AccountSessionContext = createContext<AccountSession | null>(null);
const SessionVerifyingContext = createContext(false);

export function useAccountSession(): AccountSession {
	const session = useContext(AccountSessionContext);
	if (!session) throw new Error("Account session is not available");
	return session;
}

export function SessionVerifyingProvider({
	verifying,
	children,
}: {
	verifying: boolean;
	children: ReactNode;
}): React.JSX.Element {
	return (
		<SessionVerifyingContext.Provider value={verifying}>
			{children}
		</SessionVerifyingContext.Provider>
	);
}

export function useSessionVerifying(): boolean {
	return useContext(SessionVerifyingContext);
}

export function createAccountQueryClient(
	rootDefaults: DefaultOptions = {},
): QueryClient {
	let workspace: QueryClient;
	const refreshOrganizationsOnForbidden = (
		error: unknown,
		queryKey?: readonly unknown[],
	): void => {
		if (!isForbidden(error)) return;
		if (
			queryKey &&
			queryKey[0] === organizationListKey[0] &&
			(queryKey[1] === organizationListKey[1] ||
				queryKey[1] === organizationDetailPrefix[1])
		) {
			return;
		}
		void workspace.invalidateQueries({ queryKey: organizationListKey });
		void workspace.invalidateQueries({ queryKey: organizationDetailPrefix });
	};
	workspace = new QueryClient({
		defaultOptions: {
			...rootDefaults,
			queries: {
				...rootDefaults.queries,
				refetchOnWindowFocus: false,
			},
		},
		queryCache: new QueryCache({
			onError: (error, query) =>
				refreshOrganizationsOnForbidden(error, query.queryKey),
		}),
		mutationCache: new MutationCache({
			onError: (error) => refreshOrganizationsOnForbidden(error),
		}),
	});
	return workspace;
}

function AccountCache({
	identityUpdatedAt,
	children,
}: {
	identityUpdatedAt: number;
	children: ReactNode;
}): React.JSX.Element {
	const root = useQueryClient();
	// An old operation can finish after the cookie changes. It may only update its old client.
	const [workspace] = useState(() =>
		createAccountQueryClient(root.getDefaultOptions()),
	);
	const lastVerifiedAt = useRef(identityUpdatedAt);
	useEffect(() => {
		if (identityUpdatedAt > lastVerifiedAt.current) {
			lastVerifiedAt.current = identityUpdatedAt;
			void workspace.invalidateQueries({ type: "active" });
		}
	}, [identityUpdatedAt, workspace]);
	useEffect(
		() => () => {
			void workspace.cancelQueries();
			workspace.clear();
		},
		[workspace],
	);
	return (
		<QueryClientProvider client={workspace}>{children}</QueryClientProvider>
	);
}

export function AccountSessionProvider({
	account,
	identityUpdatedAt,
	recheck,
	children,
}: Pick<AccountSession, "account" | "recheck"> & {
	identityUpdatedAt: number;
	children: ReactNode;
}): React.JSX.Element {
	const root = useQueryClient();
	const session = useMemo(
		() => ({
			account,
			recheck,
			invalidateIdentity: () =>
				root.invalidateQueries({ queryKey: identityQueryKey, exact: true }),
		}),
		[account, recheck, root],
	);
	return (
		<AccountSessionContext.Provider value={session}>
			<AccountCache key={account.id} identityUpdatedAt={identityUpdatedAt}>
				{children}
			</AccountCache>
		</AccountSessionContext.Provider>
	);
}

export function useAccountActivity() {
	const authentication = useAuthentication();
	const sessionNotifier = useSessionNotifier();
	const { invalidateIdentity } = useAccountSession();
	const changingSession = useIsMutating({ mutationKey: sessionChangeKey }) > 0;
	const logout = useMutation({
		mutationFn: () => authentication.signOut(),
		onSuccess: () => sessionNotifier.notify(),
		onSettled: invalidateIdentity,
		networkMode: "always",
		retry: false,
	});
	return { changingSession, logout };
}
