import {
	type BackendClient,
	createBackendClient,
} from "rust-backend-template-sdk";
import { Authentication } from "./authentication";
import {
	BrowserSessionNotifier,
	csrfToken,
	type SessionNotifier,
	type WriteHeaders,
} from "./browser";

export type WorkspaceServices = {
	client: BackendClient;
	authentication: Authentication;
	sessionNotifier: SessionNotifier;
};

type CreateWorkspaceServicesOptions = {
	baseUrl: string;
	readCsrf?: () => string;
	readHeaders?: () => WriteHeaders;
	sessionNotifier?: SessionNotifier;
	fetch?: (request: Request) => Promise<Response>;
	onUnauthenticated: () => void;
};

export function createWorkspaceServices({
	baseUrl,
	readCsrf = csrfToken,
	readHeaders,
	sessionNotifier = new BrowserSessionNotifier(),
	fetch,
	onUnauthenticated,
}: CreateWorkspaceServicesOptions): WorkspaceServices {
	const client = createBackendClient(baseUrl, readCsrf, fetch);
	const headers =
		readHeaders ?? (() => ({ Origin: baseUrl, "x-csrf-token": readCsrf() }));
	const authentication = new Authentication(client, headers);
	client.use({
		async onRequest({ request }) {
			if (!["GET", "HEAD", "OPTIONS"].includes(request.method)) {
				const prepared = await authentication.prepareWrite(request.signal);
				request.headers.set("x-csrf-token", prepared["x-csrf-token"]);
			}
			return request;
		},
		onResponse({ response, schemaPath }) {
			if (
				response.status === 401 &&
				schemaPath !== "/v1/me" &&
				schemaPath !== "/v1/auth/confirm" &&
				schemaPath !==
					"/v1/organizations/{organization}/invitations/{invitation}/accept"
			) {
				onUnauthenticated();
			}
		},
	});
	return { client, authentication, sessionNotifier };
}
