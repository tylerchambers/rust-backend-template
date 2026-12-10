import { QueryErrorAlert } from "@repo/ui/components/feedback";
import { SettingsSection } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { type JSX, useState } from "react";
import { useFederation } from "../application/backend";
import type { Connection } from "../infrastructure/federation";
import { workspaceError } from "../infrastructure/workspaceResponse";
import { ConfirmAction } from "./ConfirmAction";
import { MailboxAction } from "./MailboxAction";
import { useOrganizationSso } from "./WorkSso";

export function WorkPolicy({
	organization,
	email,
}: {
	organization: { id: string; name: string };
	email: string;
}): JSX.Element | null {
	const api = useFederation();
	const policy = useOrganizationSso(organization.id);
	const [draft, setDraft] = useState<Connection | "disable" | null>(null);
	if (policy.isError)
		return (
			<QueryErrorAlert
				title="Could not load work SSO policy"
				message={workspaceError(policy.error)}
			/>
		);
	if (
		!policy.data ||
		(!policy.data.connections.length && !policy.data.required)
	)
		return null;
	const current = policy.data.connections.find(
		(c) => c.id === policy.data.required,
	);
	return (
		<SettingsSection
			title="Work SSO"
			description="Test your own work account before requiring a connection. Test a replacement before switching."
		>
			<p>
				{policy.data.required
					? `Required connection: ${current?.label ?? policy.data.required}`
					: "Work SSO is optional."}
			</p>
			<a className="text-link" href={`/organizations/${organization.id}/sso`}>
				Organization SSO sign-in link
			</a>
			{policy.data.connections.map((c) => (
				<div className="flex flex-wrap gap-2" key={c.id}>
					<MailboxAction
						label={`Test ${c.label}`}
						email={email}
						intent={{ purpose: "test", connection_id: c.id }}
						description="Verify your mailbox, then sign in at this work provider. Testing does not enable enforcement."
						complete={async () =>
							window.location.assign(
								await api.start(c.id, {
									purpose: "test",
									organization_id: organization.id,
								}),
							)
						}
					/>
					{c.id !== policy.data.required && (
						<Button
							variant="outline"
							onClick={() => setDraft(c)}
						>{`Require ${c.label}`}</Button>
					)}
				</div>
			))}
			{policy.data.required && (
				<Button
					variant="destructiveOutline"
					onClick={() => setDraft("disable")}
				>
					Disable work SSO
				</Button>
			)}
			{draft && (
				<ConfirmAction
					label={draft === "disable" ? "Disable work SSO" : "Require work SSO"}
					description={
						draft === "disable"
							? `Members of ${organization.name} will no longer need work SSO to open their workspace.`
							: `Members of ${organization.name} must prove their identity with ${draft.label} before they can open the workspace.`
					}
					submit={() =>
						draft === "disable"
							? api.disable(organization.id)
							: api.require(organization.id, draft.id)
					}
					onCancel={() => setDraft(null)}
					onSuccess={() => window.location.reload()}
				/>
			)}
		</SettingsSection>
	);
}

export function ResetWorkBinding({
	organizationId,
	userId,
	label,
}: {
	organizationId: string;
	userId: string;
	label: string;
}): JSX.Element | null {
	const policy = useOrganizationSso(organizationId);
	const api = useFederation();
	const [draft, setDraft] = useState<Connection | null>(null);
	if (!policy.isSuccess || !policy.data.connections.length) return null;
	return (
		<>
			{policy.data.connections.map((c) => (
				<Button
					key={c.id}
					size="sm"
					variant="destructiveGhost"
					aria-label={`Reset ${c.label} for ${label}`}
					onClick={() => setDraft(c)}
				>{`Reset ${c.label}`}</Button>
			))}
			{draft && (
				<ConfirmAction
					destructive
					label="Reset work identity"
					description={`Reset ${label}’s ${draft.label} identity? Existing proof is invalidated and they must enroll again.`}
					submit={() => api.reset(organizationId, draft.id, userId)}
					onCancel={() => setDraft(null)}
					onSuccess={() => window.location.reload()}
				/>
			)}
		</>
	);
}
