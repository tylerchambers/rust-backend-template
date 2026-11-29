import { ArrowLeft, ExternalLink } from "lucide-react";
import { type JSX, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useBackend, useSessionNotifier } from "../application/backend";
import { Button } from "../components/ui/button";
import {
	Card,
	CardContent,
	CardDescription,
	CardFooter,
	CardHeader,
	CardTitle,
} from "../components/ui/card";
import { type InvitationLink, parseInvitationFragment } from "../domain/team";
import { authenticationMessage } from "../infrastructure/authentication";
import { acceptInvitation } from "../infrastructure/invitations";
import { QueryErrorAlert, Spinner, StatusNotice } from "./shared/Feedback";

type AcceptanceState =
	| { status: "missing" | "ready" | "pending" }
	| { status: "accepted"; organizationId: string }
	| { status: "error"; message: string };

export function AcceptInvitation(): JSX.Element {
	const client = useBackend();
	const sessionNotifier = useSessionNotifier();
	const link = useRef<InvitationLink | null>(null);
	const submitting = useRef(false);
	const openOrganizationRef = useRef<HTMLAnchorElement | null>(null);
	const [state, setState] = useState<AcceptanceState>({ status: "missing" });

	useLayoutEffect(() => {
		function capture(): void {
			const parsed = parseInvitationFragment(window.location.hash.slice(1));
			window.history.replaceState(null, "", window.location.pathname);
			link.current = parsed;
			submitting.current = false;
			setState({ status: parsed ? "ready" : "missing" });
		}
		function onHashChange(event: HashChangeEvent): void {
			if (event.newURL === window.location.href) capture();
		}
		if (window.location.href.includes("#")) capture();
		window.addEventListener("hashchange", onHashChange);
		return () => window.removeEventListener("hashchange", onHashChange);
	}, []);

	useEffect(() => {
		if (state.status === "accepted") {
			openOrganizationRef.current?.focus({ preventScroll: true });
		}
	}, [state.status]);

	async function accept(): Promise<void> {
		const submitted = link.current;
		if (
			!submitted ||
			submitting.current ||
			state.status === "pending" ||
			state.status === "accepted" ||
			window.location.href.includes("#")
		) {
			return;
		}
		submitting.current = true;
		setState({ status: "pending" });
		let failure: string | undefined;
		try {
			await acceptInvitation(client, submitted);
		} catch (error) {
			failure = authenticationMessage(error);
		} finally {
			if (submitted === link.current) submitting.current = false;
		}
		if (submitted !== link.current || window.location.href.includes("#"))
			return;
		if (failure !== undefined) {
			setState({ status: "error", message: failure });
			return;
		}
		sessionNotifier.notify();
		setState({
			status: "accepted",
			organizationId: submitted.organizationId,
		});
	}

	return (
		<Card className="mx-auto w-full max-w-md">
			<CardHeader>
				<CardTitle>
					<h1 className="text-xl font-semibold tracking-tight">
						Organization invitation
					</h1>
				</CardTitle>
				{state.status === "missing" && (
					<CardDescription>
						Open the full invitation link from your email.
					</CardDescription>
				)}
			</CardHeader>
			{state.status !== "missing" && (
				<CardContent className="space-y-4">
					{state.status === "accepted" ? (
						<div className="space-y-4">
							<StatusNotice message="Invitation accepted." />
							<Button asChild>
								<a
									ref={openOrganizationRef}
									href={`/#/organizations/${state.organizationId}`}
								>
									Open organization
								</a>
							</Button>
						</div>
					) : (
						<>
							<p className="text-sm leading-relaxed text-muted-foreground">
								<a
									href="/"
									target="_blank"
									rel="noopener noreferrer"
									className="inline-flex items-center gap-1 rounded-sm font-medium text-primary underline underline-offset-4 hover:opacity-80"
								>
									Sign in to Project desk (new tab)
									<ExternalLink className="size-3.5" aria-hidden="true" />
								</a>{" "}
								with the invited email address, then return here.
							</p>
							{state.status === "error" && (
								<QueryErrorAlert
									title="Invitation not accepted"
									message={state.message}
								/>
							)}
							<Button
								onClick={accept}
								disabled={state.status === "pending"}
								className="w-full sm:w-auto"
							>
								{state.status === "pending" && <Spinner />}
								Accept invitation
							</Button>
						</>
					)}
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
