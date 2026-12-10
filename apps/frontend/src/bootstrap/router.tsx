import { PageHeader, SettingsPage } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import {
	createBrowserHistory,
	createRootRoute,
	createRoute,
	createRouter,
	Link,
	Outlet,
	type Router,
} from "@tanstack/react-router";
import type { JSX } from "react";
import { useAccountSession } from "../application/accountSession";
import { AccountDeletion } from "../presentation/AccountDeletion";
import { AccountSettings } from "../presentation/AccountSettings";
import { AppearanceSettings } from "../presentation/AppearanceSettings";
import { CreateOrganization } from "../presentation/CreateOrganization";
import { NotificationCenter } from "../presentation/notifications/NotificationCenter";
import { Organizations } from "../presentation/Organizations";
import { OrganizationWorkspace } from "../presentation/OrganizationWorkspace";
import { ProjectPage } from "../presentation/projects/ProjectPage";
import { RecipientInvitations } from "../presentation/RecipientInvitations";
import { SessionGate } from "../presentation/SessionGate";
import { Sessions } from "../presentation/Sessions";
import { SignInMethods } from "../presentation/SignInMethods";
import { WorkEntry } from "../presentation/WorkSso";
import { WorkspaceBreadcrumbs } from "../presentation/WorkspaceBreadcrumbs";

function NotFound(): JSX.Element {
	return (
		<div className="space-y-4">
			<PageHeader
				title="Page not found"
				description="The workspace route you requested does not exist."
			/>
			<Button asChild variant="outline">
				<Link to="/">Back to organizations</Link>
			</Button>
		</div>
	);
}

const rootRoute = createRootRoute({
	validateSearch: (search): { federation?: "pending" | "account" } =>
		search.federation === "pending" || search.federation === "account"
			? { federation: search.federation }
			: {},
	component: () => (
		<SessionGate>
			<Outlet />
		</SessionGate>
	),
	notFoundComponent: NotFound,
});

const home = createRoute({
	getParentRoute: () => rootRoute,
	path: "/",
	component: Organizations,
});

const accountSettings = createRoute({
	getParentRoute: () => rootRoute,
	path: "/account/settings",
	component: () => (
		<SettingsPage
			title="Account settings"
			description="Manage your sign-in email, sessions, and appearance."
		>
			<SignInMethods />
			<AccountSettings />
			<Sessions />
			<AppearanceSettings />
			<AccountDeletion />
		</SettingsPage>
	),
});

const invites = createRoute({
	getParentRoute: () => rootRoute,
	path: "/invites",
	component: RecipientInvitations,
});

const notifications = createRoute({
	getParentRoute: () => rootRoute,
	path: "/notifications",
	validateSearch: (search): { filter?: "dismissed" | "all" } =>
		search.filter === "dismissed" || search.filter === "all"
			? { filter: search.filter }
			: {},
	component: NotificationCenter,
});

const newOrganization = createRoute({
	getParentRoute: () => rootRoute,
	path: "/organizations/new",
	component: () => (
		<div className="space-y-6">
			<WorkspaceBreadcrumbs current="New organization" />
			<CreateOrganization />
		</div>
	),
});

const organization = createRoute({
	getParentRoute: () => rootRoute,
	path: "/organizations/$organizationId",
	component: function OrganizationRoute() {
		const { organizationId } = organization.useParams();
		return (
			<OrganizationWorkspace
				key={organizationId}
				organizationId={organizationId}
			/>
		);
	},
});

const workSso = createRoute({
	getParentRoute: () => rootRoute,
	path: "/organizations/$organizationId/sso",
	component: function WorkSsoRoute() {
		const { organizationId } = workSso.useParams();
		const { account } = useAccountSession();
		return <WorkEntry organizationId={organizationId} email={account.email} />;
	},
});

const organizationSettings = createRoute({
	getParentRoute: () => rootRoute,
	path: "/organizations/$organizationId/settings",
	component: function OrganizationSettingsRoute() {
		const { organizationId } = organizationSettings.useParams();
		return (
			<OrganizationWorkspace
				key={organizationId}
				organizationId={organizationId}
				page="settings"
			/>
		);
	},
});

const newProject = createRoute({
	getParentRoute: () => rootRoute,
	path: "/organizations/$organizationId/projects/new",
	component: function NewProjectRoute() {
		const { organizationId } = newProject.useParams();
		return (
			<OrganizationWorkspace
				key={organizationId}
				organizationId={organizationId}
				page="new-project"
			/>
		);
	},
});

const project = createRoute({
	getParentRoute: () => rootRoute,
	path: "/organizations/$organizationId/projects/$projectId",
	component: function ProjectRoute() {
		return <ProjectPage {...project.useParams()} />;
	},
});

const projectSettings = createRoute({
	getParentRoute: () => rootRoute,
	path: "/organizations/$organizationId/projects/$projectId/settings",
	component: function ProjectSettingsRoute() {
		return <ProjectPage {...projectSettings.useParams()} page="settings" />;
	},
});

const newInvitation = createRoute({
	getParentRoute: () => rootRoute,
	path: "/organizations/$organizationId/invitations/new",
	component: function NewInvitationRoute() {
		const { organizationId } = newInvitation.useParams();
		return (
			<OrganizationWorkspace
				key={organizationId}
				organizationId={organizationId}
				page="new-invitation"
			/>
		);
	},
});

const routeTree = rootRoute.addChildren([
	home,
	accountSettings,
	invites,
	notifications,
	newOrganization,
	organization,
	workSso,
	organizationSettings,
	newProject,
	project,
	projectSettings,
	newInvitation,
]);
type WorkspaceRouter = Router<typeof routeTree>;

export function createWorkspaceRouter(): WorkspaceRouter {
	return createRouter({ routeTree, history: createBrowserHistory() });
}

declare module "@tanstack/react-router" {
	interface Register {
		router: WorkspaceRouter;
	}
}
