import "./styles.css";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { BackendContext } from "./application/backend";
import {
	captureEmailChangeLinks,
	EmailChangeLinks,
} from "./application/emailChangeLink";
import { createWorkspaceRouter } from "./bootstrap/router";
import { identityQueryKey } from "./infrastructure/authentication";
import { BrowserSessionNotifier } from "./infrastructure/browser";
import { themePreference } from "./infrastructure/theme";
import { createWorkspaceServices } from "./infrastructure/workspaceClient";
import { ConfirmSignIn } from "./presentation/ConfirmSignIn";
import { ProjectDesk } from "./presentation/ProjectDesk";

const root = document.getElementById("root");
if (!root) throw new Error("Missing application root");

themePreference.initialize();

const queries = new QueryClient({
	defaultOptions: {
		queries: { retry: false },
		mutations: { retry: false, networkMode: "always" },
	},
});
const sessionNotifier = new BrowserSessionNotifier();
const services = createWorkspaceServices({
	baseUrl: window.location.origin,
	sessionNotifier,
	onUnauthenticated() {
		sessionNotifier.notify();
		void queries.invalidateQueries({
			queryKey: identityQueryKey,
			exact: true,
		});
	},
});

// Capture credentials before the workspace router reads browser history.
const page =
	window.location.pathname === "/sign-in" ? (
		<ProjectDesk homeHref="/">
			<ConfirmSignIn />
		</ProjectDesk>
	) : (
		<EmailChangeLinks.Provider value={captureEmailChangeLinks()}>
			<RouterProvider router={createWorkspaceRouter()} />
		</EmailChangeLinks.Provider>
	);

createRoot(root).render(
	<StrictMode>
		<QueryClientProvider client={queries}>
			<BackendContext.Provider value={services}>{page}</BackendContext.Provider>
		</QueryClientProvider>
	</StrictMode>,
);
