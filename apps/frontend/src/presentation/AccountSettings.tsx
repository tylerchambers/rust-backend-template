import {
	LoadingNotice,
	QueryErrorAlert,
	StatusNotice,
} from "@repo/ui/components/feedback";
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
			<FormField
				id={id}
				label="New sign-in email"
				description="We’ll send a confirmation link and a six-digit code to this address. Use either one in this browser."
				required
			>
				<Input
					id={id}
					type="email"
					autoComplete="email"
					aria-describedby={`${id}-description`}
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
				Send confirmation email
			</Button>
		</StackedForm>
	);
}

function ConfirmEmailForm({
	disabled,
	onConfirm,
}: {
	disabled: boolean;
	onConfirm: (code: string) => void;
}): JSX.Element {
	const id = useId();
	const [code, setCode] = useState("");
	const valid = /^[0-9]{6}$/.test(code);
	return (
		<StackedForm
			compact
			onSubmit={(event) => {
				event.preventDefault();
				if (!disabled && valid) {
					onConfirm(code);
					setCode("");
				}
			}}
		>
			<FormField
				id={id}
				label="Confirmation code"
				description="You’ll stay signed in on all your devices."
				required
			>
				<Input
					id={id}
					name="code"
					type="text"
					inputMode="numeric"
					autoComplete="one-time-code"
					pattern="[0-9]{6}"
					maxLength={6}
					required
					value={code}
					disabled={disabled}
					aria-describedby={`${id}-description`}
					onChange={(event) => setCode(event.target.value)}
				/>
			</FormField>
			<Button type="submit" disabled={disabled || !valid}>
				Confirm email change
			</Button>
		</StackedForm>
	);
}

export function AccountSettings(): JSX.Element {
	const { account, changeState, request, confirm, submitProof } =
		useAccountSettings();
	// A link can confirm the change in another tab. Wait for the verified
	// account to update rather than relying on this tab's mutation result.
	const [previousEmail, setPreviousEmail] = useState(account.email);
	const changed = account.email !== previousEmail && changeState.data === null;
	const verifying = useSessionVerifying();
	const disabled = verifying || request.isPending || confirm.isPending;
	return (
		<SettingsSection
			title="Sign-in email"
			description={`Current verified address: ${account.email}`}
		>
			{changed && (
				<StatusNotice message="Sign-in email updated. Use your new address the next time you sign in." />
			)}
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
						setPreviousEmail(account.email);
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
									? `Open the link we emailed to ${changeState.data.email} in this browser, or enter the six-digit code below.`
									: `A change to ${changeState.data.email} is pending. Open the link or enter the six-digit code in the browser where you requested the change.`}{" "}
								The link and code expire at{" "}
								<time dateTime={changeState.data.expiresAt}>
									{/* Intl truncates the omitted seconds, so the shown time never overstates validity. */}
									{new Date(changeState.data.expiresAt).toLocaleTimeString([], {
										hour: "numeric",
										minute: "2-digit",
									})}
								</time>
								.
							</p>
						</AlertDescription>
					</Alert>
					{changeState.data.requestedInThisSession && (
						<ConfirmEmailForm
							key={changeState.data.expiresAt}
							disabled={disabled}
							onConfirm={(code) => submitProof({ code })}
						/>
					)}
				</>
			)}
			{!changed && request.isError && (
				<QueryErrorAlert
					title="Email change request"
					message={authenticationMessage(request.error)}
				/>
			)}
			{!changed && confirm.isError && (
				<QueryErrorAlert
					title="Email not changed"
					message={authenticationMessage(confirm.error)}
				/>
			)}
		</SettingsSection>
	);
}
