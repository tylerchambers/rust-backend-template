import { LoadingNotice, QueryErrorAlert } from "@repo/ui/components/feedback";
import { PageHeader } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { type UseQueryResult, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowLeft } from "lucide-react";
import type { JSX } from "react";
import { z } from "zod";
import { useAccountSession } from "../application/accountSession";
import { useBackend } from "../application/backend";
import {
	type Organization,
	organizationDetail,
} from "../infrastructure/organizations";
import {
	isWorkspaceUnavailableToUser,
	workspaceError,
} from "../infrastructure/workspaceResponse";
import { InviteMember } from "./InviteMember";
import { OrdinarySignIn } from "./OrdinarySignIn";
import { OrganizationSettings } from "./OrganizationSettings";
import { Projects } from "./Projects";
import { CreateProject } from "./projects/CreateProject";
import { SettingsLink } from "./SettingsLink";
import { WorkEntry } from "./WorkSso";
import { WorkspaceBreadcrumbs } from "./WorkspaceBreadcrumbs";

type OrganizationPage =
	| "workspace"
	| "settings"
	| "new-project"
	| "new-invitation";
const organizationIdSchema = z.uuid();

function OrganizationView({
	organizationId,
	page,
}: {
	organizationId: string;
	page: OrganizationPage;
}): JSX.Element {
	const { account } = useAccountSession();
	const organization = useQuery(
		organizationDetail(useBackend(), organizationId),
	);
	const visibleOrg = isWorkspaceUnavailableToUser(organization.error)
		? undefined
		: organization.data;
	const labels = {
		workspace: visibleOrg?.name ?? "Organization",
		settings: "Settings",
		"new-project": "New project",
		"new-invitation": "Invite member",
	};
	return (
		<div className="space-y-6">
			<WorkspaceBreadcrumbs
				current={labels[page]}
				organizationId={page === "workspace" ? undefined : organizationId}
				organizationName={visibleOrg?.name}
				viaSettings={page === "new-invitation"}
			/>
			{isWorkspaceUnavailableToUser(organization.error) && (
				<>
					<WorkEntry
						organizationId={organizationId}
						email={account.email}
						requiredOnly
					/>
					<OrdinarySignIn />
				</>
			)}
			<OrganizationContent organization={organization} page={page} />
		</div>
	);
}

function OrganizationContent({
	organization,
	page,
}: {
	organization: UseQueryResult<Organization>;
	page: OrganizationPage;
}): JSX.Element {
	if (organization.isPending) {
		return <LoadingNotice text="Loading organization…" />;
	}
	if (organization.isError) {
		if (isWorkspaceUnavailableToUser(organization.error)) {
			return (
				<div className="max-w-lg space-y-4">
					<PageHeader
						title="Organization not available"
						description="This organization could not be found or you no longer have access to it."
					/>
					<Button asChild variant="outline">
						<Link to="/">
							<ArrowLeft aria-hidden="true" />
							Back to organizations
						</Link>
					</Button>
				</div>
			);
		}
		return (
			<QueryErrorAlert
				title="Could not load organization"
				message={workspaceError(organization.error)}
				retrying={organization.isFetching}
				onRetry={() => void organization.refetch()}
			/>
		);
	}
	const org = organization.data;
	const organizationId = org.id;
	if (page === "new-project") return <CreateProject organizationId={org.id} />;
	if (page === "new-invitation") {
		if (org.isAdmin) return <InviteMember organizationId={org.id} />;
		return (
			<div className="max-w-lg space-y-4">
				<PageHeader
					title="Only admins can invite members"
					description="Ask an organization admin to send an invitation."
				/>
				<Button asChild variant="outline">
					<Link
						to="/organizations/$organizationId/settings"
						params={{ organizationId }}
					>
						<ArrowLeft aria-hidden="true" />
						Back to settings
					</Link>
				</Button>
			</div>
		);
	}
	if (page === "settings")
		return <OrganizationSettings key={`${org.id}:${org.isAdmin}`} org={org} />;
	return (
		<div className="space-y-6">
			<PageHeader
				title={org.name}
				titleAction={
					<SettingsLink
						to="/organizations/$organizationId/settings"
						params={{ organizationId }}
						label="Organization settings"
					/>
				}
			/>
			<Projects organizationId={org.id} />
		</div>
	);
}

export function OrganizationWorkspace({
	organizationId,
	page = "workspace",
}: {
	organizationId: string;
	page?: OrganizationPage;
}): JSX.Element {
	const id = organizationIdSchema.safeParse(organizationId.toLowerCase());
	if (id.success)
		return <OrganizationView organizationId={id.data} page={page} />;
	return (
		<div className="space-y-6">
			<WorkspaceBreadcrumbs current="Invalid organization link" />
			<PageHeader
				title="Invalid organization link"
				description="The organization identifier in this link is not valid."
			/>
			<Button asChild variant="outline">
				<Link to="/">
					<ArrowLeft aria-hidden="true" />
					Back to organizations
				</Link>
			</Button>
		</div>
	);
}
