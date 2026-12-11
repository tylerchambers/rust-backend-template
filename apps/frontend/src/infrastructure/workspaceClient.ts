import {
	type CustomerClient,
	cookieCsrfToken,
	createCustomerClient,
} from "rust-backend-template-sdk";
import { Authentication } from "./authentication";
import { BrowserSessionNotifier, type SessionNotifier } from "./browser";

export type WorkspaceServices = {
	client: CustomerClient;
	authentication: Authentication;
	sessionNotifier: SessionNotifier;
};

type CreateWorkspaceServicesOptions = {
	baseUrl: string;
	/** Reads the parsed `__Host-csrf` cookie; defaults to `document.cookie`. */
	readCsrfCookie?: () => string;
	sessionNotifier?: SessionNotifier;
	fetch?: (request: Request) => Promise<Response>;
	onUnauthenticated: () => void;
};

export function createWorkspaceServices({
	baseUrl,
	readCsrfCookie,
	sessionNotifier = new BrowserSessionNotifier(),
	fetch,
	onUnauthenticated,
}: CreateWorkspaceServicesOptions): WorkspaceServices {
	const csrfToken = cookieCsrfToken({
		baseUrl,
		bootstrapPath: "/v1/auth/confirmation",
		...(readCsrfCookie && { readCookie: readCsrfCookie }),
		...(fetch && { fetch }),
	});
	const client = createCustomerClient({
		baseUrl,
		csrfToken,
		...(fetch && { fetch }),
	});
	client.use({
		onResponse({ response, schemaPath }) {
			if (
				response.status === 401 &&
				schemaPath !== "/v1/me" &&
				schemaPath !== "/v1/auth/confirm"
			) {
				onUnauthenticated();
			}
		},
	});
	return {
		client,
		authentication: new Authentication(client, csrfToken),
		sessionNotifier,
	};
}
