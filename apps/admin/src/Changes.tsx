import { ConfirmationDialog } from "@repo/ui/components/confirmation-dialog";
import { QueryErrorAlert, StatusNotice } from "@repo/ui/components/feedback";
import { FormField } from "@repo/ui/components/form-field";
import { SettingsSection } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { Input } from "@repo/ui/components/ui/input";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { type JSX, useContext, useId, useRef, useState } from "react";
import { ChangeError, errorMessage } from "./api";
import { useAdminApi } from "./context";
import { auditReason, type Transition } from "./models";
import { OperatorSessionChecking } from "./operatorSession";
import { resourceDetailKey, resourceListKey } from "./resources";

const changes = {
	suspend: "Suspend account",
	restore: "Restore",
	archive: "Archive",
	revoke: "Revoke",
} as const;

type Draft = {
	label: string;
	description: string;
	change:
		| Transition
		| "provision"
		| { resource: "organizations"; id: string; action: "recover_sso" };
};
function ChangeDialog({
	draft,
	close,
	complete,
}: {
	draft: Draft;
	close: () => void;
	complete: () => void;
}): JSX.Element {
	const api = useAdminApi();
	const cache = useQueryClient();
	const checking = useContext(OperatorSessionChecking);
	const [reason, setReason] = useState("");
	const [email, setEmail] = useState("");
	const [inputError, setInputError] = useState("");
	const id = useId();
	const form = useRef<HTMLFormElement>(null);
	const mutation = useMutation({
		mutationFn: async () => {
			if (draft.change === "provision") await api.provision(email, reason);
			else if (draft.change.action === "recover_sso")
				await api.recoverSso(draft.change.id, reason);
			else await api.change(draft.change, reason);
		},
		onSuccess: complete,
	});
	const error = mutation.error;
	const unconfirmed =
		error instanceof ChangeError && error.outcome === "unknown";
	function dismiss(): void {
		if (
			unconfirmed ||
			(error instanceof ChangeError &&
				(error.status === 404 || error.status === 409))
		) {
			const queryKey =
				draft.change === "provision"
					? resourceListKey({ resource: "operators" })
					: resourceDetailKey(draft.change.resource, draft.change.id);
			void cache.invalidateQueries({ queryKey });
		}
		close();
	}
	function confirm(): void {
		if (checking || mutation.isPending) return;
		if (unconfirmed) {
			dismiss();
			return;
		}
		if (!form.current?.reportValidity()) return;
		const checked = auditReason.safeParse(reason);
		if (!checked.success) {
			setInputError(checked.error.issues[0]?.message ?? "Enter a reason.");
			return;
		}
		setInputError("");
		mutation.mutate();
	}
	return (
		<ConfirmationDialog
			label={unconfirmed ? "Review current state" : draft.label}
			description={draft.description}
			destructive={
				!unconfirmed &&
				draft.change !== "provision" &&
				draft.change.action !== "restore"
			}
			pending={mutation.isPending}
			suspended={checking}
			onCancel={dismiss}
			onConfirm={confirm}
		>
			<form
				ref={form}
				hidden={unconfirmed}
				className="space-y-3"
				onSubmit={(event) => {
					event.preventDefault();
					confirm();
				}}
			>
				{draft.change === "provision" && (
					<FormField id={`${id}-email`} label="Operator email" required>
						<Input
							id={`${id}-email`}
							type="email"
							required
							value={email}
							disabled={checking || mutation.isPending || unconfirmed}
							onChange={(event) => setEmail(event.target.value)}
						/>
					</FormField>
				)}
				<FormField
					id={`${id}-reason`}
					label="Reason"
					required
					description="Recorded in the audit log. Do not include credentials or sensitive information."
					error={inputError || undefined}
				>
					<Input
						id={`${id}-reason`}
						value={reason}
						onChange={(event) => setReason(event.target.value)}
						required
						disabled={checking || mutation.isPending || unconfirmed}
						aria-describedby={`${id}-reason-description`}
					/>
				</FormField>
			</form>
			{mutation.isError && (
				<QueryErrorAlert
					title={
						unconfirmed
							? "Change outcome unknown"
							: error instanceof ChangeError
								? "Change not applied"
								: "Change not sent"
					}
					message={errorMessage(error)}
				/>
			)}
		</ConfirmationDialog>
	);
}

export function ProvisionOperator(): JSX.Element {
	const [open, setOpen] = useState(false);
	const [success, setSuccess] = useState(false);
	const cache = useQueryClient();
	return (
		<>
			<Button
				size="sm"
				onClick={() => {
					setOpen(true);
					setSuccess(false);
				}}
			>
				Provision operator
			</Button>
			{open && (
				<ChangeDialog
					draft={{
						label: "Provision operator",
						description:
							"Grant installation-wide administrative access to this mailbox. Organization membership does not grant operator access.",
						change: "provision",
					}}
					close={() => setOpen(false)}
					complete={() => {
						setOpen(false);
						setSuccess(true);
						void cache.invalidateQueries();
					}}
				/>
			)}
			{success && (
				<span role="status" className="text-xs text-success-text">
					Operator provisioned.
				</span>
			)}
		</>
	);
}

export function Lifecycle({
	noun,
	name,
	change,
}: {
	noun: string;
	name: string;
	change: Transition | null;
}): JSX.Element {
	const cache = useQueryClient();
	const [draft, setDraft] = useState<Draft | null>(null);
	const [success, setSuccess] = useState("");
	const label = change
		? change.action === "suspend"
			? changes.suspend
			: `${changes[change.action]} ${noun.toLowerCase()}`
		: "";
	const description =
		change?.resource === "operators"
			? "Revocation ends this operator’s access to every tenant. The final active platform administrator cannot be revoked."
			: change?.resource === "accounts" && change.action === "suspend"
				? "Suspension prevents this account from accessing the customer application. Its memberships are retained."
				: change?.resource === "organizations" && change.action === "archive"
					? "Archive this organization without removing its memberships or projects."
					: change?.resource === "invitations"
						? "Revocation prevents the recipient from accepting this invitation."
						: "Review the current state before applying a lifecycle change.";
	return (
		<SettingsSection
			title={noun === "Operator" ? "Operator access" : "Lifecycle"}
		>
			{success && <StatusNotice message={success} />}
			{change ? (
				<div className="space-y-2">
					<p className="text-secondary-foreground">{description}</p>
					<Button
						variant={
							change.action === "restore" ? "outline" : "destructiveOutline"
						}
						onClick={() => {
							setSuccess("");
							setDraft({
								label,
								description: `${label}: ${name}. ${change.resource === "projects" ? `Reviewed project version: ${change.version}. ` : ""}${description}`,
								change,
							});
						}}
					>
						{label}
					</Button>
				</div>
			) : (
				<p className="text-secondary-foreground">
					No lifecycle actions are available in this state.
				</p>
			)}
			{draft && (
				<ChangeDialog
					draft={draft}
					close={() => setDraft(null)}
					complete={() => {
						setDraft(null);
						setSuccess("Change applied and recorded in the audit log.");
						void cache.invalidateQueries();
					}}
				/>
			)}
		</SettingsSection>
	);
}
export function RecoverSso({
	id,
	name,
}: {
	id: string;
	name: string;
}): JSX.Element {
	const [open, setOpen] = useState(false);
	const [done, setDone] = useState(false);
	return (
		<SettingsSection
			title="Work SSO recovery"
			description="Turn off enforcement for this organization without granting a customer session or membership."
		>
			{done && (
				<StatusNotice message="Recovery applied and recorded in the audit log." />
			)}
			<Button
				variant="destructiveOutline"
				onClick={() => {
					setDone(false);
					setOpen(true);
				}}
			>
				Recover work SSO
			</Button>
			{open && (
				<ChangeDialog
					draft={{
						label: "Recover work SSO",
						description: `Disable work SSO enforcement for ${name} (${id})? Supply the reason for this recovery.`,
						change: { resource: "organizations", id, action: "recover_sso" },
					}}
					close={() => setOpen(false)}
					complete={() => {
						setOpen(false);
						setDone(true);
					}}
				/>
			)}
		</SettingsSection>
	);
}
