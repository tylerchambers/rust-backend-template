import {
	LoadingNotice,
	QueryErrorAlert,
	Spinner,
} from "@repo/ui/components/feedback";
import { FormField } from "@repo/ui/components/form-field";
import { FormActions } from "@repo/ui/components/form-layout";
import { Button } from "@repo/ui/components/ui/button";
import {
	Card,
	CardContent,
	CardDescription,
	CardHeader,
} from "@repo/ui/components/ui/card";
import { Input } from "@repo/ui/components/ui/input";
import {
	type FormEvent,
	type JSX,
	useEffect,
	useId,
	useRef,
	useState,
} from "react";
import {
	useAuthentication,
	useFederation,
	useSessionNotifier,
} from "../application/backend";
import { usePendingConnection } from "../application/federation";
import { authenticationMessage } from "../infrastructure/authentication";

import { PublicConnections } from "./FederationButtons";

type Step = "request" | "sent" | "manual";

export function SignIn({
	checking,
	mode = "default",
}: {
	checking: boolean;
	mode?: "default" | "pending" | "account";
}): JSX.Element {
	const pendingFederation = mode === "pending";
	const authentication = useAuthentication();
	const federation = useFederation();
	const notifier = useSessionNotifier();
	const id = useId();
	const [step, setStep] = useState<Step>("request");
	const [email, setEmail] = useState("");
	const [error, setError] = useState("");
	const [pending, setPending] = useState(false);
	const submitting = useRef(false);
	const emailInput = useRef<HTMLInputElement>(null);
	const codeInput = useRef<HTMLInputElement>(null);
	const previousStep = useRef(step);
	useEffect(() => {
		if (previousStep.current !== step) {
			const field =
				step === "sent" ||
				(step === "manual" && emailInput.current?.validity.valid)
					? codeInput
					: emailInput;
			field.current?.focus();
			previousStep.current = step;
		}
	}, [step]);

	async function submit(event: FormEvent<HTMLFormElement>): Promise<void> {
		event.preventDefault();
		if (checking || submitting.current) return;
		const code = new FormData(event.currentTarget).get("code");
		submitting.current = true;
		setPending(true);
		setError("");
		try {
			if (step === "request") {
				if (pendingFederation)
					await federation.mailbox(email, { purpose: "pending" });
				else await authentication.requestSignIn(email.trim());
				setStep("sent");
			} else if (typeof code === "string") {
				await authentication.confirmSignIn({ email: email.trim(), code });
				notifier.notify();
				if (mode !== "default") window.location.replace("/");
				else window.location.reload();
			}
		} catch (cause) {
			setError(authenticationMessage(cause));
		} finally {
			submitting.current = false;
			setPending(false);
		}
	}

	return (
		<Card className="mx-auto w-full max-w-md">
			<CardHeader>
				<h1>
					{step === "request"
						? pendingFederation
							? "Verify your mailbox"
							: mode === "account"
								? "Sign in to your ordinary account"
								: "Welcome to Project desk"
						: step === "sent"
							? "Check your inbox"
							: "Sign in with a code"}
				</h1>
				<CardDescription className="wrap-anywhere">
					{step === "request"
						? pendingFederation
							? "Use the mailbox you want to connect. After verification, review and confirm the connection in this browser."
							: "Sign in or create an account with your email address."
						: step === "sent"
							? `Open the link we emailed to ${email.trim()}, or enter the six-digit code below.`
							: "Use the email address and six-digit code from your sign-in or invitation email."}
				</CardDescription>
			</CardHeader>
			<CardContent>
				<form
					onSubmit={submit}
					onChange={() => error && setError("")}
					className="space-y-4"
				>
					{step !== "sent" && (
						<FormField id={id} label="Email address" required>
							<Input
								id={id}
								ref={emailInput}
								name="email"
								type="email"
								required
								maxLength={254}
								autoComplete="email"
								autoCapitalize="none"
								spellCheck={false}
								disabled={pending}
								value={email}
								onChange={(e) => setEmail(e.currentTarget.value)}
							/>
						</FormField>
					)}
					{step !== "request" && (
						<FormField id={`${id}-code`} label="Sign-in code" required>
							<Input
								id={`${id}-code`}
								ref={codeInput}
								name="code"
								type="text"
								inputMode="numeric"
								autoComplete="one-time-code"
								pattern="[0-9]{6}"
								maxLength={6}
								required
								disabled={pending}
							/>
						</FormField>
					)}
					{error && (
						<QueryErrorAlert
							title={
								step === "request"
									? "Could not send email"
									: "Sign-in not confirmed"
							}
							message={error}
						/>
					)}
					<FormActions>
						<Button type="submit" disabled={checking || pending}>
							{pending && <Spinner />}
							{step === "request" ? "Send sign-in email" : "Sign in"}
						</Button>
						<Button
							type="button"
							variant="outline"
							disabled={pending}
							onClick={() => {
								setError("");
								setStep(step === "request" ? "manual" : "request");
							}}
						>
							{step === "request" ? "Enter a code" : "Back to email"}
						</Button>
					</FormActions>
				</form>
				{pendingFederation && (
					<a href="/" className="text-link">
						Continue with ordinary sign-in instead
					</a>
				)}
				{step === "request" && mode === "default" && (
					<PublicConnections disabled={checking || pending} />
				)}
			</CardContent>
		</Card>
	);
}
export function PendingSignIn({
	checking,
}: {
	checking: boolean;
}): JSX.Element {
	const pending = usePendingConnection();
	if (pending.isPending)
		return <LoadingNotice text="Checking the sign-in connection…" />;
	if (pending.isError || !pending.data)
		return (
			<div className="mx-auto max-w-md space-y-3">
				<QueryErrorAlert
					title={
						pending.isError
							? "Sign-in connection unavailable"
							: "Sign-in connection expired"
					}
					message="Sign in by email. You can connect a provider later in Account settings."
				/>
				<a className="text-link" href="/">
					Continue with email sign-in
				</a>
			</div>
		);
	return <SignIn checking={checking} mode="pending" />;
}
