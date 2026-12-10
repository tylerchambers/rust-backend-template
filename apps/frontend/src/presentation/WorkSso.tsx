import { LoadingNotice, QueryErrorAlert } from "@repo/ui/components/feedback";
import { PageSection, SectionHeader } from "@repo/ui/components/page-header";
import { useQuery } from "@tanstack/react-query";
import type { JSX } from "react";
import { z } from "zod";
import { useFederation } from "../application/backend";
import { workspaceError } from "../infrastructure/workspaceResponse";
import { StartFederation } from "./FederationButtons";
import { MailboxAction } from "./MailboxAction";

export function useOrganizationSso(organization: string) {
	const api = useFederation();
	return useQuery({
		queryKey: ["federation", "organization", organization],
		queryFn: ({ signal }) => api.organization(organization, signal),
		enabled: z.uuid().safeParse(organization).success,
	});
}

/** Work discovery uses an explicit organization route, never a typed mailbox or hostname. */
export function WorkEntry({
	organizationId,
	email,
	requiredOnly = false,
}: {
	organizationId: string;
	email?: string;
	requiredOnly?: boolean;
}): JSX.Element | null {
	const api = useFederation();
	const policy = useOrganizationSso(organizationId);
	if (!z.uuid().safeParse(organizationId).success)
		return <p>Invalid organization link.</p>;
	if (policy.isError)
		return requiredOnly ? null : (
			<QueryErrorAlert
				title="Work SSO unavailable"
				message={workspaceError(policy.error)}
				onRetry={() => void policy.refetch()}
			/>
		);
	if (policy.isPending)
		return requiredOnly ? null : <LoadingNotice text="Finding work sign-in…" />;
	if (requiredOnly && !policy.data.required) return null;
	const choices = policy.data.required
		? policy.data.connections.filter((c) => c.id === policy.data.required)
		: policy.data.connections;
	return (
		<PageSection>
			<SectionHeader title="Work SSO" />
			{choices.length === 0 ? (
				<p>
					No work sign-in connection is available. Contact the organization
					administrator.
				</p>
			) : (
				<>
					<p>
						{email
							? "Use your enrolled work account to unlock this organization. If this is your first visit, enroll with your verified mailbox."
							: "Use your organization’s work account to continue."}
					</p>
					{choices.map((c) => (
						<div key={c.id} className="flex flex-wrap items-start gap-2">
							<StartFederation
								connection={c.id}
								intent={{
									purpose: email ? "unlock" : "sign_in",
									organization_id: organizationId,
								}}
								label={
									email
										? `Unlock with ${c.label}`
										: `Sign in with work SSO: ${c.label}`
								}
							/>
							{email && (
								<MailboxAction
									email={email}
									label={`Enroll with ${c.label}`}
									description="Verify your local mailbox and work identity in this browser. Enrollment does not accept an invitation."
									intent={{ purpose: "enroll", connection_id: c.id }}
									complete={async () =>
										window.location.assign(
											await api.start(c.id, {
												purpose: "enroll",
												organization_id: organizationId,
											}),
										)
									}
								/>
							)}
						</div>
					))}
				</>
			)}
		</PageSection>
	);
}
