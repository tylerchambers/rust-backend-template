import { QueryErrorAlert, Spinner } from "@repo/ui/components/feedback";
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
import { useAuthentication, useSessionNotifier } from "../application/backend";
import { useCaptcha } from "../application/captcha";
import { useEmailChangeLink } from "../application/emailChangeLink";
import {
	authenticationMessage,
	signedOutEmailChange,
} from "../infrastructure/authentication";
import { CaptchaField } from "./CaptchaField";

type Step = "request" | "sent" | "manual";

export function SignIn({ checking }: { checking: boolean }): JSX.Element {
	const authentication = useAuthentication();
	const notifier = useSessionNotifier();
	const captcha = useCaptcha("sign_in");
	const id = useId();
	const [step, setStep] = useState<Step>("request");
	const [email, setEmail] = useState("");
	const [error, setError] = useState<{ title: string; message: string } | null>(
		null,
	);
	const [pending, setPending] = useState(false);
	const submitting = useRef(false);
	const emailInput = useRef<HTMLInputElement>(null);
	const codeInput = useRef<HTMLInputElement>(null);
	const previousStep = useRef(step);
	useEmailChangeLink(() =>
		setError({ title: "Email not changed", message: signedOutEmailChange }),
	);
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
		setError(null);
		try {
			if (step === "request") {
				try {
					await authentication.requestSignIn(
						email.trim(),
						captcha.requireToken(),
					);
				} finally {
					// The server spends the token whatever the outcome.
					captcha.reset();
				}
				setStep("sent");
			} else if (typeof code === "string") {
				await authentication.confirmSignIn({ email: email.trim(), code });
				notifier.notify();
				window.location.reload();
			}
		} catch (cause) {
			setError({
				title:
					step === "request" ? "Could not send email" : "Sign-in not confirmed",
				message: authenticationMessage(cause),
			});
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
						? "Welcome to Project desk"
						: step === "sent"
							? "Check your inbox"
							: "Sign in with a code"}
				</h1>
				<CardDescription className="wrap-anywhere">
					{step === "request"
						? "Sign in or create an account with your email address."
						: step === "sent"
							? `Open the link we emailed to ${email.trim()}, or enter the six-digit code below.`
							: "Use the email address and six-digit code from your sign-in or invitation email."}
				</CardDescription>
			</CardHeader>
			<CardContent>
				<form
					onSubmit={submit}
					onChange={() => error && setError(null)}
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
					{step === "request" && (
						<CaptchaField captcha={captcha} disabled={pending} />
					)}
					{error && <QueryErrorAlert {...error} />}
					<FormActions>
						<Button
							type="submit"
							disabled={
								checking || pending || (step === "request" && !captcha.token)
							}
						>
							{pending && <Spinner />}
							{step === "request" ? "Send sign-in email" : "Sign in"}
						</Button>
						<Button
							type="button"
							variant="outline"
							disabled={pending}
							onClick={() => {
								setError(null);
								setStep(step === "request" ? "manual" : "request");
							}}
						>
							{step === "request" ? "Enter a code" : "Back to email"}
						</Button>
					</FormActions>
				</form>
			</CardContent>
		</Card>
	);
}
