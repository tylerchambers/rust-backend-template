import { type UseQueryResult, useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { ArrowLeft, History, Plus, Settings, Users } from "lucide-react";
import type { JSX } from "react";
import { z } from "zod";
import { useBackend } from "../application/backend";
import { Button } from "../components/ui/button";
import {
	Card,
	CardContent,
	CardDescription,
	CardHeader,
	CardTitle,
} from "../components/ui/card";
import {
	Tabs,
	TabsContent,
	TabsList,
	TabsTrigger,
} from "../components/ui/tabs";
import {
	type Organization,
	organizationDetail,
} from "../infrastructure/organizations";
import {
	isWorkspaceUnavailableToUser,
	workspaceError,
} from "../infrastructure/workspaceResponse";
import { AuditEvents } from "./AuditEvents";
import { Invitations } from "./Invitations";
import { InviteMember } from "./InviteMember";
import { Members } from "./Members";
import { OrganizationActions } from "./OrganizationActions";
import { Projects } from "./Projects";
import { CreateProject } from "./projects/CreateProject";
import { LoadingNotice, QueryErrorAlert } from "./shared/Feedback";
import { PageHeader } from "./shared/PageHeader";
import { RoleBadge } from "./shared/StatusBadge";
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
				<Card className="max-w-md">
					<CardHeader>
						<CardTitle>
							<h1 className="text-xl font-semibold tracking-tight">
								Organization not available
							</h1>
						</CardTitle>
						<CardDescription>
							This organization could not be found or you no longer have access
							to it.
						</CardDescription>
					</CardHeader>
					<CardContent>
						<Button asChild variant="outline">
							<Link to="/">
								<ArrowLeft aria-hidden="true" />
								Back to organizations
							</Link>
						</Button>
					</CardContent>
				</Card>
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
			<Card className="max-w-md">
				<CardHeader>
					<CardTitle>
						<h1 className="text-xl font-semibold tracking-tight">
							Only admins can invite members
						</h1>
					</CardTitle>
					<CardDescription>
						Ask an organization admin to send an invitation.
					</CardDescription>
				</CardHeader>
				<CardContent>
					<Button asChild variant="outline">
						<Link
							to="/organizations/$organizationId/settings"
							params={{ organizationId }}
						>
							<ArrowLeft aria-hidden="true" />
							Back to settings
						</Link>
					</Button>
				</CardContent>
			</Card>
		);
	}
	if (page === "settings") return <OrganizationSettings org={org} />;
	return (
		<div className="space-y-6">
			<PageHeader
				title={org.name}
				badge={<RoleBadge isAdmin={org.isAdmin} />}
				actions={
					<>
						<Button asChild variant="outline">
							<Link
								to="/organizations/$organizationId/settings"
								params={{ organizationId }}
								aria-label="Organization settings"
								title="Organization settings"
							>
								<Settings aria-hidden="true" />
								<span>Settings</span>
							</Link>
						</Button>
						<Button asChild>
							<Link
								to="/organizations/$organizationId/projects/new"
								params={{ organizationId }}
							>
								<Plus aria-hidden="true" />
								New project
							</Link>
						</Button>
					</>
				}
			/>
			<Projects organizationId={org.id} />
		</div>
	);
}

const settingsRoute = getRouteApi("/organizations/$organizationId/settings");

function OrganizationSettings({ org }: { org: Organization }): JSX.Element {
	const { tab } = settingsRoute.useSearch();
	const navigate = settingsRoute.useNavigate();
	const activeTab = org.isAdmin && tab === "audit" ? "audit" : "members";

	return (
		<div className="space-y-6">
			<PageHeader
				title={`${org.name} settings`}
				badge={<RoleBadge isAdmin={org.isAdmin} />}
			/>
			<Tabs
				value={activeTab}
				onValueChange={(next) => {
					void navigate({
						search: next === "audit" ? { tab: "audit" } : {},
						replace: true,
					});
				}}
			>
				<TabsList aria-label="Organization settings">
					<TabsTrigger value="members">
						<Users className="size-4" aria-hidden="true" />
						Members
					</TabsTrigger>
					{org.isAdmin && (
						<TabsTrigger value="audit">
							<History className="size-4" aria-hidden="true" />
							Audit events
						</TabsTrigger>
					)}
				</TabsList>
				<TabsContent value="members">
					<div className="space-y-8">
						<Members organizationId={org.id} isAdmin={org.isAdmin} />
						{org.isAdmin && <Invitations organizationId={org.id} />}
					</div>
				</TabsContent>
				{org.isAdmin && (
					<TabsContent value="audit">
						<AuditEvents organizationId={org.id} />
					</TabsContent>
				)}
			</Tabs>
			<OrganizationActions key={`${org.id}:${org.isAdmin}`} org={org} />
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
			<Card className="max-w-md">
				<CardHeader>
					<CardTitle>
						<h1 className="text-xl font-semibold tracking-tight">
							Invalid organization link
						</h1>
					</CardTitle>
					<CardDescription>
						The organization identifier in this link is not valid.
					</CardDescription>
				</CardHeader>
				<CardContent>
					<Button asChild variant="outline">
						<Link to="/">
							<ArrowLeft aria-hidden="true" />
							Back to organizations
						</Link>
					</Button>
				</CardContent>
			</Card>
		</div>
	);
}
