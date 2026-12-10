import {
	LoadingNotice,
	QueryErrorAlert,
	StatusNotice,
} from "@repo/ui/components/feedback";
import { SettingsSection } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { useMutation, useQuery } from "@tanstack/react-query";
import { type JSX, useState } from "react";
import { useFederation } from "../application/backend";
import { usePendingConnection } from "../application/federation";
import {
	isForbidden,
	workspaceError,
} from "../infrastructure/workspaceResponse";
import { MailboxAction } from "./MailboxAction";
import { OrdinarySignIn } from "./OrdinarySignIn";

export function SignInMethods(): JSX.Element {
	const api = useFederation();
	const methods = useQuery({
		queryKey: ["federation", "methods"],
		queryFn: ({ signal }) => api.methods(signal),
	});
	const publicList = useQuery({
		queryKey: ["federation", "public"],
		queryFn: ({ signal }) => api.connections(signal),
	});
	return (
		<SettingsSection
			title="Sign-in methods"
			description="Email login remains available when you disconnect a provider."
		>
			{isForbidden(methods.error) && <OrdinarySignIn />}
			{methods.isError ? (
				<QueryErrorAlert
					title="Sign-in methods unavailable"
					message={workspaceError(methods.error)}
				/>
			) : methods.isPending ? (
				<LoadingNotice text="Loading sign-in methods…" />
			) : (
				<>
					<p>
						Verified mailbox: <strong>{methods.data.email}</strong>
					</p>
					{methods.data.linked.map((c) => (
						<MailboxAction
							key={c.id}
							email={methods.data.email}
							label={`Disconnect ${c.label}`}
							description="This retires sessions issued through this connection. Verify your mailbox to continue."
							intent={{ purpose: "disconnect", connection_id: c.id }}
							complete={async () => {
								await api.disconnect(c.id);
								window.location.reload();
							}}
						/>
					))}
					{publicList.isError ? (
						<QueryErrorAlert
							title="Available providers unavailable"
							message={workspaceError(publicList.error)}
						/>
					) : (
						publicList.data
							?.filter(
								(c) => !methods.data.linked.some((link) => link.id === c.id),
							)
							.map((c) => (
								<MailboxAction
									key={c.id}
									email={methods.data.email}
									label={`Connect ${c.label}`}
									description="Verify your mailbox before connecting your provider account."
									intent={{ purpose: "link", connection_id: c.id }}
									complete={async () =>
										window.location.assign(
											await api.start(c.id, { purpose: "link" }),
										)
									}
								/>
							))
					)}
				</>
			)}
		</SettingsSection>
	);
}

export function PendingConnection({
	email,
	requested = false,
}: {
	email: string;
	requested?: boolean;
}): JSX.Element | null {
	const api = useFederation();
	const [dismissed, setDismissed] = useState(false);
	const pending = usePendingConnection();
	const confirm = useMutation({
		mutationFn: () => api.confirmPending(),
		onSuccess: () => void pending.refetch(),
	});
	if (dismissed) return null;
	if (confirm.isSuccess)
		return (
			<StatusNotice message="Connection confirmed. You can continue to your workspace or invitations." />
		);
	if (pending.isError || (requested && pending.isSuccess && !pending.data))
		return (
			<QueryErrorAlert
				title="Connection unavailable"
				message="Sign-in by email still works. If the connection expired, start again or connect it in Account settings."
			/>
		);
	if (!pending.data) return null;
	const { connection, account_label } = pending.data;
	return (
		<SettingsSection
			title="Review sign-in connection"
			description="Confirm only if both accounts are yours."
		>
			<dl>
				<dt>Project desk mailbox</dt>
				<dd>{email}</dd>
				<dt>Provider</dt>
				<dd>{connection.label}</dd>
				{account_label && (
					<>
						<dt>Provider account</dt>
						<dd>{account_label}</dd>
					</>
				)}
			</dl>
			<div className="flex flex-wrap gap-2">
				<Button disabled={confirm.isPending} onClick={() => confirm.mutate()}>
					Confirm connection
				</Button>
				<Button
					variant="outline"
					disabled={confirm.isPending}
					onClick={() => setDismissed(true)}
				>
					Not now
				</Button>
			</div>
			{confirm.isError && (
				<QueryErrorAlert
					title="Connection not confirmed"
					message={workspaceError(confirm.error)}
				/>
			)}
		</SettingsSection>
	);
}
