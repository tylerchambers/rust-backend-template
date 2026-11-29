import { createContext, useContext } from "react";
import type { BackendClient } from "rust-backend-template-sdk";
import type { Authentication } from "../infrastructure/authentication";
import type { SessionNotifier } from "../infrastructure/browser";
import type { WorkspaceServices } from "../infrastructure/workspaceClient";

export const BackendContext = createContext<WorkspaceServices | null>(null);

function useBackendServices(): WorkspaceServices {
	const backend = useContext(BackendContext);
	if (!backend) throw new Error("Backend provider is missing");
	return backend;
}

export function useBackend(): BackendClient {
	return useBackendServices().client;
}

export function useAuthentication(): Authentication {
	return useBackendServices().authentication;
}

export function useSessionNotifier(): SessionNotifier {
	return useBackendServices().sessionNotifier;
}
