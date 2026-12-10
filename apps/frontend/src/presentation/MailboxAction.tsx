import { QueryErrorAlert } from "@repo/ui/components/feedback";
import { FormField } from "@repo/ui/components/form-field";
import { Button } from "@repo/ui/components/ui/button";
import { Input } from "@repo/ui/components/ui/input";
import { useMutation } from "@tanstack/react-query";
import { type JSX, useId, useState } from "react";
import {
	useAuthentication,
	useFederation,
	useSessionNotifier,
} from "../application/backend";
import type { MailboxIntent } from "../infrastructure/federation";
import { workspaceError } from "../infrastructure/workspaceResponse";

/** The mailbox challenge authorizes only the reviewed action. A code stays in the form, never in a URL or storage. */
export function MailboxAction({
	email,
	intent,
	label,
	description,
	complete,
}: {
	email: string;
	intent: MailboxIntent;
	label: string;
	description: string;
	complete: () => Promise<void>;
}): JSX.Element {
	const api = useFederation();
	const auth = useAuthentication();
	const notifier = useSessionNotifier();
	const id = useId();
	const [open, setOpen] = useState(false);
	const [sent, setSent] = useState(false);
	const [code, setCode] = useState("");
	const send = useMutation({
		mutationFn: () => api.mailbox(email, intent),
		onSuccess: () => setSent(true),
	});
	const finish = useMutation({
		mutationFn: async (withCode: boolean) => {
			if (withCode) {
				await auth.confirmSignIn({ email, code });
				setCode("");
				notifier.notify();
			}
			await complete();
		},
		onSuccess: () => setOpen(false),
	});
	const busy = finish.isPending || send.isPending;
	if (!open)
		return (
			<Button
				variant="outline"
				type="button"
				onClick={() => {
					setOpen(true);
					setSent(false);
					setCode("");
					send.reset();
					finish.reset();
				}}
			>
				{label}
			</Button>
		);
	return (
		<section aria-label={label} className="space-y-3 rounded-md border p-3">
			<h3>{label}</h3>
			<p>{description}</p>
			{sent ? (
				<form
					className="space-y-2"
					onSubmit={(event) => {
						event.preventDefault();
						if (!busy) finish.mutate(true);
					}}
				>
					<FormField
						id={id}
						label="Sign-in code"
						description={`Enter the six-digit code sent to ${email}.`}
						required
					>
						<Input
							id={id}
							autoComplete="one-time-code"
							inputMode="numeric"
							pattern="[0-9]{6}"
							maxLength={6}
							required
							value={code}
							onChange={(e) => setCode(e.target.value)}
							disabled={busy}
						/>
					</FormField>
					<Button type="submit" disabled={busy}>
						Verify and continue
					</Button>
				</form>
			) : (
				<Button disabled={busy} onClick={() => send.mutate()}>
					Send verification email to {email}
				</Button>
			)}
			<div className="flex flex-wrap gap-2">
				<Button
					type="button"
					disabled={busy}
					variant="outline"
					onClick={() => finish.mutate(false)}
				>
					I verified this action by email
				</Button>
				<Button
					type="button"
					disabled={busy}
					variant="ghost"
					onClick={() => setOpen(false)}
				>
					Cancel
				</Button>
			</div>
			{(send.isError || finish.isError) && (
				<QueryErrorAlert
					title="Could not complete this action"
					message={workspaceError(finish.error ?? send.error)}
				/>
			)}
		</section>
	);
}
