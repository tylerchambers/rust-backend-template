import { type JSX, useId, useState } from "react";
import { useSessionVerifying } from "../application/accountSession";
import { useAccountSettings } from "../application/accountSettings";
import { Button } from "../components/ui/button";
import { Input } from "../components/ui/input";
import { authenticationMessage } from "../infrastructure/authentication";
import { ConfirmAction } from "./ConfirmAction";
import { RecipientInvitations } from "./RecipientInvitations";
import { QueryErrorAlert, StatusNotice } from "./shared/Feedback";
import { FormField } from "./shared/FormField";
import { SectionHeader } from "./shared/PageHeader";

export function AccountSettings(): JSX.Element {
	const { account, request, confirm, deleteAccount } = useAccountSettings();
	const verifying = useSessionVerifying();
	const emailId = useId();
	const proofId = useId();
	const [email, setEmail] = useState("");
	const [proof, setProof] = useState("");
	const [deleting, setDeleting] = useState(false);
	const disabled =
		verifying || request.isPending || confirm.isPending || deleting;
	return (
		<>
			<section aria-label="Sign-in email" className="space-y-4">
				<SectionHeader
					title="Sign-in email"
					description={`Current verified address: ${account.email}`}
				/>
				<form
					className="max-w-lg space-y-3"
					onSubmit={(event) => {
						event.preventDefault();
						if (!disabled && email.trim()) {
							confirm.reset();
							request.mutate(email.trim());
						}
					}}
				>
					<FormField id={emailId} label="New sign-in email" required>
						<Input
							id={emailId}
							type="email"
							autoComplete="email"
							required
							value={email}
							disabled={disabled}
							onChange={(event) => setEmail(event.target.value)}
						/>
					</FormField>
					<Button
						type="submit"
						variant="outline"
						disabled={disabled || !email.trim()}
					>
						Send confirmation code
					</Button>
				</form>
				{request.isSuccess && (
					<StatusNotice
						message={`Check ${request.variables} for your confirmation code. It expires in 10 minutes.`}
					/>
				)}
				{request.isError && (
					<QueryErrorAlert
						title="Code not sent"
						message={authenticationMessage(request.error)}
					/>
				)}
				<form
					className="max-w-lg space-y-3"
					onSubmit={(event) => {
						event.preventDefault();
						if (!disabled && proof.trim()) {
							confirm.mutate(proof.trim());
							setProof("");
						}
					}}
				>
					<FormField
						id={proofId}
						label="Confirmation code"
						description="Paste the code in the browser where you requested it. Confirming signs out all sessions; sign in again with your new address."
						required
					>
						<Input
							id={proofId}
							type="password"
							autoComplete="one-time-code"
							required
							value={proof}
							disabled={disabled}
							aria-describedby={`${proofId}-description`}
							onChange={(event) => setProof(event.target.value)}
						/>
					</FormField>
					<Button type="submit" disabled={disabled || !proof.trim()}>
						Confirm email change
					</Button>
				</form>
				{confirm.isError && (
					<QueryErrorAlert
						title="Email not changed"
						message={authenticationMessage(confirm.error)}
					/>
				)}
			</section>
			<section aria-label="Account deletion" className="space-y-3">
				<SectionHeader
					title="Delete account"
					description="If you are an organization's only active administrator, appoint another administrator or delete the organization first."
				/>
				<Button
					variant="destructive"
					disabled={disabled}
					onClick={() => setDeleting(true)}
				>
					Delete account
				</Button>
				{deleting && (
					<ConfirmAction
						destructive
						label="Permanently delete account"
						description={`Delete the account for ${account.email}? This removes your memberships and signs out every session. Signing in later creates a new account.`}
						submit={deleteAccount}
						onCancel={() => setDeleting(false)}
						onSuccess={() => setDeleting(false)}
					/>
				)}
			</section>
			<RecipientInvitations />
		</>
	);
}
