import { ArrowLeft } from "lucide-react";
import { type JSX, useLayoutEffect, useRef, useState } from "react";
import { useAuthentication, useSessionNotifier } from "../application/backend";
import { Button } from "../components/ui/button";
import {
	Card,
	CardContent,
	CardDescription,
	CardFooter,
	CardHeader,
	CardTitle,
} from "../components/ui/card";
import { authenticationMessage } from "../infrastructure/authentication";
import { QueryErrorAlert, Spinner } from "./shared/Feedback";

type ConfirmationState =
	| { status: "missing" | "ready" | "pending" }
	| { status: "error"; message: string };

export function ConfirmSignIn(): JSX.Element {
	const authentication = useAuthentication();
	const sessionNotifier = useSessionNotifier();
	const link = useRef<{ token: string } | null>(null);
	const submitting = useRef(false);
	const [state, setState] = useState<ConfirmationState>({ status: "missing" });

	useLayoutEffect(() => {
		function capture(): void {
			const token = window.location.hash.slice(1);
			window.history.replaceState(null, "", window.location.pathname);
			link.current = token ? { token } : null;
			submitting.current = false;
			setState({ status: token ? "ready" : "missing" });
		}
		function onHashChange(event: HashChangeEvent): void {
			if (event.newURL === window.location.href) capture();
		}
		if (window.location.href.includes("#")) capture();
		window.addEventListener("hashchange", onHashChange);
		return () => window.removeEventListener("hashchange", onHashChange);
	}, []);

	async function confirm(): Promise<void> {
		const submitted = link.current;
		if (
			!submitted ||
			submitting.current ||
			state.status === "pending" ||
			window.location.href.includes("#")
		)
			return;
		submitting.current = true;
		setState({ status: "pending" });
		let failure: string | undefined;
		try {
			await authentication.confirmLink(submitted.token);
		} catch (error) {
			failure = authenticationMessage(error);
		} finally {
			if (submitted === link.current) submitting.current = false;
		}
		// A replacement can reach the address bar before its hashchange event runs.
		if (submitted !== link.current || window.location.href.includes("#"))
			return;
		if (failure !== undefined) {
			setState({ status: "error", message: failure });
			return;
		}
		sessionNotifier.notify();
		window.location.replace("/");
	}

	return (
		<Card className="mx-auto w-full max-w-md">
			<CardHeader>
				<CardTitle>
					<h1 className="text-xl font-semibold tracking-tight">Sign in</h1>
				</CardTitle>
				<CardDescription>
					{state.status === "missing"
						? "Open the full sign-in link from your email."
						: "Confirm to sign in to Project desk in this browser."}
				</CardDescription>
			</CardHeader>
			{state.status !== "missing" && (
				<CardContent className="space-y-4">
					{state.status === "error" && (
						<QueryErrorAlert
							title="Sign-in not confirmed"
							message={state.message}
						/>
					)}
					<Button
						onClick={confirm}
						disabled={state.status === "pending"}
						className="w-full sm:w-auto"
					>
						{state.status === "pending" && <Spinner />}
						Confirm sign in
					</Button>
				</CardContent>
			)}
			<CardFooter className="border-t pt-4">
				<a
					href="/"
					className="inline-flex items-center gap-1.5 rounded-sm text-sm text-muted-foreground transition-colors hover:text-foreground"
				>
					<ArrowLeft className="size-3.5" aria-hidden="true" />
					Back to Project desk
				</a>
			</CardFooter>
		</Card>
	);
}
