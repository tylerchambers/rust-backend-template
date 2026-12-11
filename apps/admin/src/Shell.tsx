import { DarkModeToggle } from "@repo/ui/components/dark-mode-toggle";
import { LoadingNotice, QueryErrorAlert } from "@repo/ui/components/feedback";
import { Button } from "@repo/ui/components/ui/button";
import {
	MutationCache,
	QueryCache,
	QueryClient,
	QueryClientProvider,
	useMutation,
	useQuery,
} from "@tanstack/react-query";
import { Link, useRouterState } from "@tanstack/react-router";
import {
	Building2,
	Folder,
	History,
	Mail,
	PanelLeft,
	ShieldCheck,
	UserRoundCog,
	Users,
} from "lucide-react";
import { type JSX, type ReactNode, useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { AdminError, errorMessage } from "./api";
import { useAdminApi } from "./context";
import type { Collection, Operator } from "./models";
import { titles } from "./navigation";
import { OperatorSessionChecking } from "./operatorSession";
import { operatorSessionKey } from "./resources";
import { SignIn } from "./SignIn";
import { themePreference } from "./theme";

const groups: { title: string; resources: Collection[] }[] = [
	{
		title: "Resources",
		resources: ["accounts", "organizations", "projects", "invitations"],
	},
	{ title: "Operations", resources: ["audit-log"] },
	{ title: "Platform", resources: ["operators"] },
];
const icons = {
	accounts: Users,
	organizations: Building2,
	projects: Folder,
	invitations: Mail,
	"audit-log": History,
	operators: UserRoundCog,
};
const channelName = "platform:operator-session";

function SignedIn({
	operator,
	sessionChanged,
	refresh,
	children,
}: {
	operator: Operator;
	sessionChanged: () => Promise<void>;
	refresh: () => void;
	children: ReactNode;
}): JSX.Element {
	const api = useAdminApi();
	const [cache] = useState(() => {
		const check = (err: unknown) => {
			if (err instanceof AdminError && err.status === 401) refresh();
		};
		return new QueryClient({
			queryCache: new QueryCache({ onError: check }),
			mutationCache: new MutationCache({ onError: check }),
			defaultOptions: {
				queries: { retry: false, refetchOnWindowFocus: false },
				mutations: { retry: false, networkMode: "always" },
			},
		});
	});
	useEffect(() => {
		return () => {
			void cache.cancelQueries();
			cache.clear();
		};
	}, [cache]);
	const signOut = useMutation({
		mutationFn: () => api.logout(),
		onSuccess: sessionChanged,
	});
	const pathname = useRouterState({
		select: (state) => state.location.pathname,
	});
	const selected = pathname.split("/", 2)[1] || "accounts";
	const [menu, setMenu] = useState(false);
	return (
		<div className="min-h-screen">
			<a href="#admin-main" className="sr-only focus:not-sr-only">
				Skip to content
			</a>
			<header className="sticky top-0 z-20 flex h-12 items-center gap-2 border-b bg-card px-3 md:px-5">
				<Button
					variant="ghost"
					size="icon-sm"
					className="md:hidden"
					aria-label="Toggle navigation"
					aria-expanded={menu}
					aria-controls="admin-nav"
					onClick={() => setMenu(!menu)}
				>
					<PanelLeft />
				</Button>
				<Link
					to="/"
					className="flex items-center gap-2 text-base font-semibold"
				>
					<ShieldCheck className="size-5 text-primary" aria-hidden="true" />
					Administration
				</Link>
				<div className="ms-auto">
					<DarkModeToggle preference={themePreference} />
				</div>
				<span className="hidden truncate text-xs text-secondary-foreground sm:block">
					{operator.email}
				</span>
				<Button
					variant="outline"
					size="sm"
					className="sm:ms-1"
					disabled={signOut.isPending}
					onClick={() => signOut.mutate()}
				>
					Sign out
				</Button>
			</header>
			<div className="md:grid md:grid-cols-[12.5rem_minmax(0,1fr)]">
				<nav
					id="admin-nav"
					aria-label="Administration navigation"
					className={`${menu ? "block" : "hidden"} border-b bg-card p-3 md:sticky md:top-12 md:block md:h-[calc(100dvh-3rem)] md:overflow-y-auto md:border-e md:border-b-0`}
				>
					{groups.map((group) => (
						<section key={group.title} className="mb-5">
							<h2 className="px-2 pb-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
								{group.title}
							</h2>
							<ul className="space-y-0.5">
								{group.resources.map((resource) => {
									const Icon = icons[resource];
									return (
										<li key={resource}>
											<Link
												to="/$resource"
												params={{ resource }}
												onClick={() => setMenu(false)}
												aria-current={
													selected === resource ? "page" : undefined
												}
												className={`flex items-center gap-2 rounded-sm px-2 py-1.5 ${selected === resource ? "bg-accent font-semibold text-accent-foreground" : "hover:bg-secondary"}`}
											>
												<Icon className="size-4" aria-hidden="true" />
												{titles[resource]}
											</Link>
										</li>
									);
								})}
							</ul>
						</section>
					))}
				</nav>
				<main
					id="admin-main"
					className="w-full min-w-0 max-w-[104rem] space-y-4 px-4 py-5 lg:px-7"
				>
					{signOut.isError && (
						<QueryErrorAlert
							title="Could not sign out"
							message={errorMessage(signOut.error)}
						/>
					)}
					<QueryClientProvider client={cache}>{children}</QueryClientProvider>
				</main>
			</div>
		</div>
	);
}

export function SessionGate({
	children,
}: {
	children: ReactNode;
}): JSX.Element {
	const api = useAdminApi();
	const session = useQuery({
		queryKey: operatorSessionKey,
		queryFn: ({ signal }) => api.me(signal),
		retry: false,
		networkMode: "always",
		staleTime: 0,
		gcTime: 0,
		refetchOnWindowFocus: false,
	});
	const { refetch } = session;
	const channelRef = useRef<BroadcastChannel | null>(null);
	const [crossTabCheck, setCrossTabCheck] = useState(false);
	useEffect(() => {
		const recheck = () => {
			if (document.visibilityState === "hidden") return;
			void refetch({ cancelRefetch: false });
		};
		window.addEventListener("focus", recheck);
		document.addEventListener("visibilitychange", recheck);
		return () => {
			window.removeEventListener("focus", recheck);
			document.removeEventListener("visibilitychange", recheck);
		};
	}, [refetch]);
	useEffect(() => {
		if (typeof BroadcastChannel === "undefined") return;
		const channel = new BroadcastChannel(channelName);
		channelRef.current = channel;
		let latest = 0;
		channel.onmessage = async () => {
			const check = ++latest;
			// Lock now, rather than waiting for the query observer's batched update.
			flushSync(() => setCrossTabCheck(true));
			await refetch();
			if (check === latest) setCrossTabCheck(false);
		};
		return () => {
			latest++;
			channelRef.current = null;
			channel.close();
		};
	}, [refetch]);
	async function sessionChanged(): Promise<void> {
		channelRef.current?.postMessage("changed");
		await refetch();
	}
	if (session.data && !session.isError) {
		const checking = crossTabCheck || session.isFetching;
		return (
			<OperatorSessionChecking value={checking}>
				{checking && (
					<div className="p-5">
						<LoadingNotice text="Checking your session…" />
					</div>
				)}
				<div hidden={checking} inert={checking}>
					<SignedIn
						key={session.data.id}
						operator={session.data}
						sessionChanged={sessionChanged}
						refresh={() => {
							void refetch();
						}}
					>
						{children}
					</SignedIn>
				</div>
			</OperatorSessionChecking>
		);
	}
	return (
		<>
			<header className="flex h-12 items-center gap-2 border-b bg-card px-5 text-base font-semibold">
				<ShieldCheck className="size-5 text-primary" />
				Administration
			</header>
			<main>
				{session.isPending ? (
					<div className="p-5">
						<LoadingNotice text="Checking your session…" />
					</div>
				) : session.isError ? (
					<div className="p-5">
						<QueryErrorAlert
							title="Could not verify your session"
							message={errorMessage(session.error)}
							retrying={session.isFetching}
							onRetry={() => {
								void refetch();
							}}
						/>
					</div>
				) : (
					<SignIn signedIn={sessionChanged} />
				)}
			</main>
		</>
	);
}
