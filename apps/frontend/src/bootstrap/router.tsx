import {
	createBrowserHistory,
	createRootRoute,
	createRoute,
	createRouter,
	Link,
	Outlet,
	type Router,
} from "@tanstack/react-router";
import { ArrowLeft } from "lucide-react";
import type { JSX } from "react";
import { Button } from "../components/ui/button";
import {
	Card,
	CardContent,
	CardDescription,
	CardHeader,
	CardTitle,
} from "../components/ui/card";
import { AccountDeletion } from "../presentation/AccountDeletion";
import { AccountSettings } from "../presentation/AccountSettings";
import { CreateOrganization } from "../presentation/CreateOrganization";
import { NotificationCenter } from "../presentation/notifications/NotificationCenter";
import { Organizations } from "../presentation/Organizations";
import { OrganizationWorkspace } from "../presentation/OrganizationWorkspace";
import { ProjectPage } from "../presentation/projects/ProjectPage";
import { RecipientInvitations } from "../presentation/RecipientInvitations";
import { SessionGate } from "../presentation/SessionGate";
import { Sessions } from "../presentation/Sessions";
import { PageHeader } from "../presentation/shared/PageHeader";
import { WorkspaceBreadcrumbs } from "../presentation/WorkspaceBreadcrumbs";

function NotFound(): JSX.Element {
	return (
		<Card className="max-w-md">
			<CardHeader>
				<CardTitle>
					<h1 className="text-xl font-semibold tracking-tight">
						Page not found
					</h1>
				</CardTitle>
				<CardDescription>
					The workspace route you requested does not exist.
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

const rootRoute = createRootRoute({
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
		<div className="space-y-6">
			<PageHeader
				title="Account settings"
				description="Manage your email and browser sessions."
			/>
			<AccountSettings />
			<Sessions />
			<AccountDeletion />
		</div>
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
	component: () => (
		<div className="space-y-6">
			<NotificationCenter />
		</div>
	),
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
	organizationSettings,
	newProject,
	project,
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
