import { ArrowLeft } from "lucide-react";
import { type JSX, useLayoutEffect, useRef, useState } from "react";
import { useAuthentication, useSessionNotifier } from "../application/backend";
import {
	Card,
	CardContent,
	CardFooter,
	CardHeader,
	CardTitle,
} from "../components/ui/card";
import { authenticationMessage } from "../infrastructure/authentication";
import { LoadingNotice, QueryErrorAlert } from "./shared/Feedback";

type ConfirmationState =
	| { status: "missing" | "pending" }
	| { status: "error"; message: string };

export function ConfirmSignIn(): JSX.Element {
	const authentication = useAuthentication();
	const sessionNotifier = useSessionNotifier();
	const generation = useRef(0);
	const exchange = useRef<Promise<void> | null>(null);
	const [state, setState] = useState<ConfirmationState>({ status: "missing" });
	const destination =
		new URLSearchParams(window.location.search).get("next") === "invites"
			? "/invites"
			: "/";

	useLayoutEffect(() => {
		function capture(): void {
			if ("prerendering" in document && document.prerendering) return;
			if (!window.location.href.includes("#")) return;
			const token = window.location.hash.slice(1);
			window.history.replaceState(
				window.history.state,
				"",
				window.location.pathname + window.location.search,
			);
			const current = ++generation.current;
			if (!token) {
				setState({ status: "missing" });
				return;
			}
			setState({ status: "pending" });
			async function signIn(): Promise<void> {
				if (generation.current !== current) return;
				try {
					await authentication.confirmSignIn({ token });
				} catch (error) {
					if (generation.current === current) {
						setState({
							status: "error",
							message: authenticationMessage(error),
						});
					}
					return;
				}
				sessionNotifier.notify();
				if (generation.current === current && !window.location.hash)
					window.location.replace(destination);
			}
			// Replacement links must set their session cookies in navigation order.
			exchange.current = exchange.current
				? exchange.current.then(signIn)
				: signIn();
		}
		function onHashChange(event: HashChangeEvent): void {
			if (event.newURL === window.location.href) capture();
		}
		capture();
		document.addEventListener("prerenderingchange", capture);
		window.addEventListener("hashchange", onHashChange);
		return () => {
			document.removeEventListener("prerenderingchange", capture);
			window.removeEventListener("hashchange", onHashChange);
		};
	}, [authentication, destination, sessionNotifier]);

	return (
		<Card className="mx-auto w-full max-w-md">
			<CardHeader>
				<CardTitle>
					<h1 className="text-xl font-semibold tracking-tight">Sign in</h1>
				</CardTitle>
			</CardHeader>
			<CardContent>
				{state.status === "error" ? (
					<QueryErrorAlert title="Could not sign in" message={state.message} />
				) : state.status === "pending" ? (
					<LoadingNotice text="Signing you in…" />
				) : (
					<p>Open the full sign-in link from your email.</p>
				)}
			</CardContent>
			{state.status !== "pending" && (
				<CardFooter className="border-t pt-4">
					<a
						href={destination}
						className="inline-flex items-center gap-1.5 rounded-sm text-sm text-muted-foreground transition-colors hover:text-foreground"
					>
						<ArrowLeft className="size-3.5" aria-hidden="true" />
						Sign in another way
					</a>
				</CardFooter>
			)}
		</Card>
	);
}
