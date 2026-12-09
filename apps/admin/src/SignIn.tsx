import {
	QueryErrorAlert,
	Spinner,
	StatusNotice,
} from "@repo/ui/components/feedback";
import { FormField } from "@repo/ui/components/form-field";
import { FormActions, StackedForm } from "@repo/ui/components/form-layout";
import { PageHeader } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { Input } from "@repo/ui/components/ui/input";
import { useMutation } from "@tanstack/react-query";
import { type JSX, useState } from "react";
import { errorMessage } from "./api";
import { useAdminApi } from "./context";

export function SignIn({
	signedIn,
}: {
	signedIn: () => Promise<void>;
}): JSX.Element {
	const api = useAdminApi();
	const [email, setEmail] = useState("");
	const [sentTo, setSentTo] = useState("");
	const [code, setCode] = useState("");
	const request = useMutation({
		mutationFn: (address: string) => api.requestCode(address),
		onSuccess: (_, address) => {
			setSentTo(address);
			setCode("");
		},
	});
	const confirm = useMutation({
		mutationFn: () => api.confirmCode(sentTo, code),
		onSuccess: signedIn,
	});
	const pending = request.isPending || confirm.isPending;
	return (
		<div className="mx-auto max-w-lg space-y-5 px-4 py-12">
			<PageHeader
				title="Operator sign-in"
				description="Use your provisioned platform operator mailbox. Customer accounts and organization administrator roles do not grant access."
			/>
			<StackedForm
				onSubmit={(event) => {
					event.preventDefault();
					if (pending) return;
					if (sentTo) {
						request.reset();
						confirm.mutate();
					} else request.mutate(email.trim());
				}}
			>
				{!sentTo ? (
					<FormField id="operator-email" label="Operator email" required>
						<Input
							id="operator-email"
							type="email"
							autoComplete="email"
							required
							disabled={pending}
							value={email}
							onChange={(event) => setEmail(event.target.value)}
						/>
					</FormField>
				) : (
					<>
						<StatusNotice
							message={`If ${sentTo} has operator access, a sign-in code has been sent.`}
						/>
						<FormField id="operator-code" label="Sign-in code" required>
							<Input
								id="operator-code"
								type="text"
								inputMode="numeric"
								pattern="[0-9]{6}"
								maxLength={6}
								autoComplete="one-time-code"
								required
								disabled={pending}
								value={code}
								onChange={(event) => setCode(event.target.value)}
							/>
						</FormField>
					</>
				)}
				{(request.isError || confirm.isError) && (
					<QueryErrorAlert
						title="Could not sign in"
						message={errorMessage(confirm.error ?? request.error)}
					/>
				)}
				<FormActions>
					<Button type="submit" disabled={pending}>
						{pending && <Spinner />}
						{sentTo ? "Sign in" : "Send sign-in code"}
					</Button>
					{sentTo && (
						<>
							<Button
								variant="outline"
								disabled={pending}
								onClick={() => {
									confirm.reset();
									request.mutate(sentTo);
								}}
							>
								Send a new code
							</Button>
							<Button
								variant="ghost"
								disabled={pending}
								onClick={() => {
									setSentTo("");
									setCode("");
									request.reset();
									confirm.reset();
								}}
							>
								Change email
							</Button>
						</>
					)}
				</FormActions>
			</StackedForm>
		</div>
	);
}
