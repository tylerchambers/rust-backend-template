import { LoadingNotice, QueryErrorAlert } from "@repo/ui/components/feedback";
import { FormField } from "@repo/ui/components/form-field";
import { StackedForm } from "@repo/ui/components/form-layout";
import { SettingsSection } from "@repo/ui/components/page-header";
import { Alert, AlertDescription } from "@repo/ui/components/ui/alert";
import { Button } from "@repo/ui/components/ui/button";
import { Input } from "@repo/ui/components/ui/input";
import { type JSX, useId, useState } from "react";
import { useSessionVerifying } from "../application/accountSession";
import { useAccountSettings } from "../application/accountSettings";
import { useCaptcha } from "../application/captcha";
import { authenticationMessage } from "../infrastructure/authentication";
import { CaptchaField } from "./CaptchaField";

function RequestEmailForm({
	disabled,
	onRequest,
}: {
	disabled: boolean;
	onRequest: (email: string, captchaToken: string) => void;
}): JSX.Element {
	const id = useId();
	const [email, setEmail] = useState("");
	const captcha = useCaptcha("email_change");
	return (
		<StackedForm
			compact
			onSubmit={(event) => {
				event.preventDefault();
				if (!disabled && email.trim() && captcha.token) {
					onRequest(email.trim(), captcha.token);
					// The server spends the token whatever the outcome.
					captcha.reset();
				}
			}}
		>
			<FormField id={id} label="New sign-in email" required>
				<Input
					id={id}
					type="email"
					autoComplete="email"
					required
					value={email}
					disabled={disabled}
					onChange={(event) => setEmail(event.target.value)}
				/>
			</FormField>
			<CaptchaField captcha={captcha} disabled={disabled} />
			<Button
				type="submit"
				disabled={disabled || !email.trim() || !captcha.token}
			>
				Send confirmation code
			</Button>
		</StackedForm>
	);
}

function ConfirmEmailForm({
	disabled,
	onConfirm,
}: {
	disabled: boolean;
	onConfirm: (proof: string) => void;
}): JSX.Element {
	const id = useId();
	const [proof, setProof] = useState("");
	return (
		<StackedForm
			compact
			onSubmit={(event) => {
				event.preventDefault();
				if (!disabled && proof.trim()) {
					onConfirm(proof.trim());
					setProof("");
				}
			}}
		>
			<FormField
				id={id}
				label="Confirmation code"
				description="Confirming signs out all sessions. Sign in again with your new address."
				required
			>
				<Input
					id={id}
					type="password"
					autoComplete="one-time-code"
					required
					value={proof}
					disabled={disabled}
					aria-describedby={`${id}-description`}
					onChange={(event) => setProof(event.target.value)}
				/>
			</FormField>
			<Button type="submit" disabled={disabled || !proof.trim()}>
				Confirm email change
			</Button>
		</StackedForm>
	);
}

export function AccountSettings(): JSX.Element {
	const { account, changeState, request, confirm } = useAccountSettings();
	const verifying = useSessionVerifying();
	const disabled = verifying || request.isPending || confirm.isPending;
	return (
		<SettingsSection
			title="Sign-in email"
			description={`Current verified address: ${account.email}`}
		>
			{changeState.isError ? (
				<QueryErrorAlert
					title="Could not check for a pending email change"
					message={authenticationMessage(changeState.error)}
					onRetry={() => void changeState.refetch()}
					retrying={changeState.isFetching}
				/>
			) : changeState.isPending ? (
				<LoadingNotice text="Checking for a pending email change…" />
			) : changeState.data === null ? (
				<RequestEmailForm
					disabled={disabled}
					onRequest={(email, captchaToken) => {
						confirm.reset();
						request.mutate({ email, captchaToken });
					}}
				/>
			) : (
				<>
					<Alert variant="info" role="status">
						<AlertDescription>
							<p className="wrap-anywhere">
								{changeState.data.requestedInThisSession
									? `Check ${changeState.data.email} for your confirmation code.`
									: `A change to ${changeState.data.email} is pending. Enter the code in the browser where you requested it.`}{" "}
								The code expires at{" "}
								<time dateTime={changeState.data.expiresAt}>
									{new Date(changeState.data.expiresAt).toLocaleTimeString()}
								</time>
								.
							</p>
						</AlertDescription>
					</Alert>
					{changeState.data.requestedInThisSession && (
						<ConfirmEmailForm
							key={changeState.data.expiresAt}
							disabled={disabled}
							onConfirm={(proof) => {
								request.reset();
								confirm.mutate(proof);
							}}
						/>
					)}
				</>
			)}
			{request.isError && (
				<QueryErrorAlert
					title="Email change request"
					message={authenticationMessage(request.error)}
				/>
			)}
			{confirm.isError && (
				<QueryErrorAlert
					title="Email not changed"
					message={authenticationMessage(confirm.error)}
				/>
			)}
		</SettingsSection>
	);
}
