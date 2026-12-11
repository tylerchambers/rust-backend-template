import "./styles.css";
import { PageHeader } from "@repo/ui/components/page-header";
import { createThemePreference } from "@repo/ui/theme";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
	createRootRoute,
	createRoute,
	createRouter,
	Link,
	Outlet,
	RouterProvider,
} from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { cookieCsrfToken, createAdminClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { AdminApi } from "./api";
import { ApiContext } from "./context";
import { resourceName } from "./models";
import { ResourcePage } from "./ResourcePage";
import { SessionGate } from "./Shell";

function NotFound() {
	return (
		<div className="space-y-3">
			<PageHeader
				title="Page not found"
				description="This administration page does not exist."
			/>
			<Link className="text-link" to="/">
				Back to accounts
			</Link>
		</div>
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
	component: () => <ResourcePage resource="accounts" />,
});
const list = createRoute({
	getParentRoute: () => rootRoute,
	path: "/$resource",
	component: function ListRoute() {
		const { resource } = list.useParams();
		if (resource === "audit-log") return <ResourcePage resource="audit-log" />;
		const name = resourceName.safeParse(resource);
		return name.success ? (
			<ResourcePage key={resource} resource={name.data} />
		) : (
			<NotFound />
		);
	},
});
const detail = createRoute({
	getParentRoute: () => rootRoute,
	path: "/$resource/$id",
	component: function DetailRoute() {
		const { resource, id } = detail.useParams();
		const name = resourceName.safeParse(resource);
		return name.success && z.uuid().safeParse(id).success ? (
			<ResourcePage
				key={`${resource}/${id}`}
				resource={name.data}
				id={id.toLowerCase()}
			/>
		) : (
			<NotFound />
		);
	},
});
const router = createRouter({
	routeTree: rootRoute.addChildren([home, list, detail]),
});
declare module "@tanstack/react-router" {
	interface Register {
		router: typeof router;
	}
}

const target = document.getElementById("root");
if (!target) throw new Error("Missing administration root");
const origin = window.location.origin;
const api = new AdminApi(
	createAdminClient({
		baseUrl: origin,
		csrfToken: cookieCsrfToken({
			baseUrl: origin,
			bootstrapPath: "/v1/admin/auth/confirmation",
		}),
	}),
);
const sessionQueries = new QueryClient({
	defaultOptions: {
		queries: { retry: false },
		mutations: { networkMode: "always", retry: false },
	},
});
createThemePreference("platform:appearance").initialize();
createRoot(target).render(
	<StrictMode>
		<ApiContext.Provider value={api}>
			<QueryClientProvider client={sessionQueries}>
				<RouterProvider router={router} />
			</QueryClientProvider>
		</ApiContext.Provider>
	</StrictMode>,
);
