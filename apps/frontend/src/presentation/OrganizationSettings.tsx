import { FormField } from "@repo/ui/components/form-field";
import { StackedForm } from "@repo/ui/components/form-layout";
import { SettingsPage, SettingsSection } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { Input } from "@repo/ui/components/ui/input";
import { Navigate } from "@tanstack/react-router";
import { type JSX, useId, useRef, useState } from "react";
import { useAccountSession } from "../application/accountSession";
import { useOrganizationChange } from "../application/organizationLifecycle";
import { workspaceName } from "../domain/workspace";
import type { Organization } from "../infrastructure/organizations";
import { ConfirmAction } from "./ConfirmAction";
import { Invitations } from "./Invitations";
import { Members } from "./Members";
import { WorkPolicy } from "./WorkPolicy";

function OrganizationNameForm({ org }: { org: Organization }): JSX.Element {
	const changeOrganization = useOrganizationChange();
	const id = useId();
	const input = useRef<HTMLInputElement>(null);
	const [name, setName] = useState<string | null>(null);
	const [reviewedName, setReviewedName] = useState<string | null>(null);
	const parsed = workspaceName.safeParse(name ?? org.name);
	const error = parsed.success ? undefined : parsed.error.issues[0]?.message;

	return (
		<>
			<StackedForm
				compact
				onSubmit={(event) => {
					event.preventDefault();
					if (parsed.success && parsed.data !== org.name)
						setReviewedName(parsed.data);
				}}
			>
				<FormField id={id} label="Organization name" required error={error}>
					<Input
						id={id}
						ref={input}
						value={name ?? org.name}
						required
						aria-invalid={Boolean(error) || undefined}
						aria-describedby={error ? `${id}-error` : undefined}
						onChange={(event) => setName(event.currentTarget.value)}
					/>
				</FormField>
				<Button
					type="submit"
					disabled={!parsed.success || parsed.data === org.name}
				>
					Save changes
				</Button>
			</StackedForm>
			{reviewedName !== null && (
				<ConfirmAction
					label="Rename organization"
					description={`Rename ${org.name} to ${reviewedName}?`}
					submit={() =>
						changeOrganization(org.id, {
							kind: "rename",
							name: reviewedName,
						})
					}
					onCancel={() => setReviewedName(null)}
					onSuccess={() => {
						setName(null);
						setReviewedName(null);
					}}
					fallbackFocusRef={input}
				/>
			)}
		</>
	);
}

function OrganizationLifecycle({ org }: { org: Organization }): JSX.Element {
	const changeOrganization = useOrganizationChange();
	const [action, setAction] = useState<"archive" | "leave" | null>(null);
	const [departed, setDeparted] = useState(false);
	if (departed) return <Navigate to="/" replace />;
	return (
		<SettingsSection title="Organization lifecycle">
			<div className="flex flex-wrap items-center gap-2">
				{org.isAdmin && (
					<Button
						variant="destructiveOutline"
						onClick={() => setAction("archive")}
					>
						Archive organization
					</Button>
				)}
				{org.canLeave && (
					<Button variant="destructiveGhost" onClick={() => setAction("leave")}>
						Leave organization
					</Button>
				)}
			</div>
			{action && (
				<ConfirmAction
					destructive
					label={
						action === "archive" ? "Archive organization" : "Leave organization"
					}
					description={
						action === "archive"
							? `Archive ${org.name}? Members won't be able to open it until an administrator restores it.`
							: `Leave ${org.name} and lose access to its projects?`
					}
					submit={() => changeOrganization(org.id, { kind: action })}
					onCancel={() => setAction(null)}
					onSuccess={() => setDeparted(true)}
				/>
			)}
		</SettingsSection>
	);
}

export function OrganizationSettings({
	org,
}: {
	org: Organization;
}): JSX.Element {
	const { account } = useAccountSession();
	return (
		<SettingsPage title={`${org.name} settings`}>
			<SettingsSection title="General">
				{org.isAdmin ? (
					<OrganizationNameForm org={org} />
				) : (
					<dl className="space-y-1">
						<dt className="font-semibold">Organization name</dt>
						<dd>{org.name}</dd>
					</dl>
				)}
			</SettingsSection>
			{org.isAdmin && <WorkPolicy organization={org} email={account.email} />}
			<Members
				organizationId={org.id}
				isAdmin={org.isAdmin}
				canLeave={org.canLeave}
			/>
			{org.isAdmin && <Invitations organizationId={org.id} />}
			{(org.isAdmin || org.canLeave) && <OrganizationLifecycle org={org} />}
		</SettingsPage>
	);
}
