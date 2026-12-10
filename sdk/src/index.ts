import createClient, { type Client } from "openapi-fetch";
import type { paths } from "./schema";

type AdminPath = "/v1/admin" | `/v1/admin/${string}`;

export type AdminPaths = {
	[K in keyof paths as K extends AdminPath ? K : never]: paths[K];
};

export type CustomerPaths = {
	[K in keyof paths as K extends AdminPath ? never : K]: paths[K];
};

export type BackendClient = Client<paths>;
export type CustomerClient = Client<CustomerPaths>;
export type AdminClient = Client<AdminPaths>;

export const API_PAGE_SIZE = 50;

const CSRF_COOKIE_PREFIX = "__Host-csrf=";
const CSRF_TOKEN_PATTERN = /^[a-f0-9]{64}$/;

export function isValidCsrfToken(token: string): boolean {
	return CSRF_TOKEN_PATTERN.test(token);
}

/** Parse the single `__Host-csrf` cookie, rejecting duplicates and non-64-hex values. */
export function parseCsrfCookie(cookieHeader: string): string {
	let token = "";
	for (const part of cookieHeader.split(";")) {
		const trimmed = part.trim();
		if (!trimmed.startsWith(CSRF_COOKIE_PREFIX)) continue;
		const value = trimmed.slice(CSRF_COOKIE_PREFIX.length);
		if (token || !CSRF_TOKEN_PATTERN.test(value)) return "";
		token = value;
	}
	return token;
}

export function nextPageCursor<Row extends { readonly id: string }>(
	page: readonly Row[],
): string | undefined;
export function nextPageCursor<
	Row,
	Key extends {
		[K in keyof Row & string]: Row[K] extends string ? K : never;
	}[keyof Row & string],
>(page: readonly Row[], key: Key): string | undefined;
export function nextPageCursor<Row>(
	page: readonly Row[],
	getKey: (row: Row) => string,
): string | undefined;
export function nextPageCursor<Row>(
	page: readonly Row[],
	keyOrGetter?: string | ((row: Row) => string),
): string | undefined {
	if (page.length !== API_PAGE_SIZE) return undefined;
	const last = page.at(-1);
	if (last === undefined) return undefined;
	if (typeof keyOrGetter === "function") return keyOrGetter(last);
	const key = keyOrGetter ?? "id";
	if (typeof last !== "object" || last === null || !(key in last)) {
		return undefined;
	}
	const cursor = (last as Record<string, unknown>)[key];
	return typeof cursor === "string" ? cursor : undefined;
}

type InFlightBootstrap = {
	controller: AbortController;
	promise: Promise<void>;
	waiters: number;
};

/**
 * Deduplicates concurrent CSRF cookie bootstrap requests while honoring
 * per-caller `AbortSignal`s: aborting one waiter does not cancel an in-flight
 * bootstrap needed by another waiter, and aborting the final waiter aborts the
 * underlying fetch.
 */
export class CsrfBootstrapper {
	readonly #fetchBootstrap: (signal: AbortSignal) => Promise<void>;
	#inFlight: InFlightBootstrap | null = null;

	constructor(fetchBootstrap: (signal: AbortSignal) => Promise<void>) {
		this.#fetchBootstrap = fetchBootstrap;
	}

	async run(signal?: AbortSignal): Promise<void> {
		signal?.throwIfAborted();
		let active = this.#inFlight;
		if (!active) {
			const controller = new AbortController();
			const promise = this.#fetchBootstrap(controller.signal).finally(() => {
				if (this.#inFlight === active) {
					this.#inFlight = null;
				}
			});
			active = { controller, promise, waiters: 0 };
			this.#inFlight = active;
		}
		active.waiters += 1;
		let released = false;
		const release = (reason?: unknown): void => {
			if (released) return;
			released = true;
			active.waiters -= 1;
			if (active.waiters === 0 && reason !== undefined) {
				if (this.#inFlight === active) {
					this.#inFlight = null;
				}
				active.controller.abort(reason);
			}
		};
		if (!signal) {
			try {
				await active.promise;
			} finally {
				release();
			}
			return;
		}
		await new Promise<void>((resolve, reject) => {
			const onAbort = (): void => {
				const reason: unknown =
					signal.reason ?? new DOMException("Aborted", "AbortError");
				release(reason);
				reject(reason);
			};
			if (signal.aborted) {
				onAbort();
				return;
			}
			signal.addEventListener("abort", onAbort, { once: true });
			active.promise.then(
				() => {
					signal.removeEventListener("abort", onAbort);
					release();
					resolve();
				},
				(error: unknown) => {
					signal.removeEventListener("abort", onAbort);
					release();
					reject(error);
				},
			);
		});
	}
}

function createTypedClient<Paths extends object>(
	baseUrl: string,
	csrfToken: () => string,
	fetch?: (request: Request) => Promise<Response>,
): Client<Paths> {
	const client = createClient<Paths>({
		baseUrl,
		credentials: "include",
		...(fetch && { fetch }),
	});
	client.use({
		onRequest({ request }) {
			if (!["GET", "HEAD", "OPTIONS"].includes(request.method)) {
				request.headers.set("x-csrf-token", csrfToken());
			}
			return request;
		},
	});
	return client;
}

/** Fetch-based typed SDK covering the entire OpenAPI contract. Supply Origin/CSRF parameters and cookies for non-browser clients.
 * Confirmation pages are HTML: use GET(path, { parseAs: "text" }).
 */
export function createBackendClient(
	baseUrl: string,
	csrfToken: () => string,
	fetch?: (request: Request) => Promise<Response>,
): BackendClient {
	return createTypedClient<paths>(baseUrl, csrfToken, fetch);
}

/** Fetch-based typed SDK restricted to customer workspace endpoints (`/v1/*`, excluding `/v1/admin/*`). */
export function createCustomerClient(
	baseUrl: string,
	csrfToken: () => string,
	fetch?: (request: Request) => Promise<Response>,
): CustomerClient {
	return createTypedClient<CustomerPaths>(baseUrl, csrfToken, fetch);
}

/** Fetch-based typed SDK restricted to platform administration endpoints (`/v1/admin/*`). */
export function createAdminClient(
	baseUrl: string,
	csrfToken: () => string,
	fetch?: (request: Request) => Promise<Response>,
): AdminClient {
	return createTypedClient<AdminPaths>(baseUrl, csrfToken, fetch);
}

export {
	beginFederation,
	type FederationIntent,
	type MailboxIntent,
	requestFederationMailbox,
} from "./federation";
export type { paths } from "./schema";
