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

function isValidCsrfToken(token: string): boolean {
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
class CsrfBootstrapper {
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
			// Waiters observe the outcome themselves; once every waiter has
			// aborted, a late failure must not surface as an unhandled rejection.
			promise.catch(() => {});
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

/** Methods the backend treats as protected writes requiring Origin and CSRF proof. */
function isProtectedWrite(method: string): boolean {
	return !["GET", "HEAD", "OPTIONS"].includes(method.toUpperCase());
}

/**
 * A protected write was not sent because no CSRF token could be obtained:
 * the bootstrap endpoint was unreachable or answered `status` (`reason:
 * "bootstrap"`), or the browser refused to store the cookie (`reason:
 * "cookie"`).
 */
export class CsrfUnavailableError extends Error {
	constructor(
		readonly reason: "bootstrap" | "cookie",
		readonly status?: number,
		options?: ErrorOptions,
	) {
		super(
			reason === "cookie"
				? "CSRF cookie was not stored"
				: `CSRF bootstrap failed${status === undefined ? "" : ` (${status})`}`,
			options,
		);
		this.name = "CsrfUnavailableError";
	}
}

/** Endpoints that set a fresh `__Host-csrf` cookie (204, no body), one per browser surface. */
export type CsrfBootstrapPath = "/v1/auth/csrf" | "/v1/admin/auth/csrf";

/**
 * The browser double-submit CSRF protocol as a `csrfToken` source: reads the
 * `__Host-csrf` cookie and, when it is missing or malformed, calls the
 * surface's bootstrap endpoint once (deduplicated across concurrent writes and
 * abortable per write) before reading it again.
 */
export function cookieCsrfToken({
	baseUrl,
	bootstrapPath,
	readCookie = () => parseCsrfCookie(document.cookie),
	fetch = globalThis.fetch,
}: {
	baseUrl: string;
	bootstrapPath: CsrfBootstrapPath;
	readCookie?: () => string;
	fetch?: (request: Request) => Promise<Response>;
}): (signal: AbortSignal) => Promise<string> {
	const bootstrapper = new CsrfBootstrapper(async (signal) => {
		let response: Response;
		try {
			response = await fetch(
				// Join like openapi-fetch so a path-prefixed baseUrl reaches the same API.
				new Request(`${baseUrl.replace(/\/+$/, "")}${bootstrapPath}`, {
					credentials: "include",
					cache: "no-store",
					redirect: "error",
					signal,
				}),
			);
		} catch (cause) {
			if (signal.aborted) throw cause;
			throw new CsrfUnavailableError("bootstrap", undefined, { cause });
		}
		if (response.status !== 204)
			throw new CsrfUnavailableError("bootstrap", response.status);
	});
	return async (signal) => {
		signal.throwIfAborted();
		if (!isValidCsrfToken(readCookie())) await bootstrapper.run(signal);
		const token = readCookie();
		if (!isValidCsrfToken(token)) throw new CsrfUnavailableError("cookie");
		return token;
	};
}

export type ClientOptions = {
	/** Exact origin of the surface being called; also sent as `Origin` on protected writes. */
	baseUrl: string;
	/**
	 * Returns the current `__Host-csrf` value for a protected write. May first
	 * bootstrap the cookie; it receives the write's abort signal.
	 */
	csrfToken: (signal: AbortSignal) => string | Promise<string>;
	fetch?: (request: Request) => Promise<Response>;
};

function createTypedClient<Paths extends object>({
	baseUrl,
	csrfToken,
	fetch,
}: ClientOptions): Client<Paths> {
	const origin = new URL(baseUrl).origin;
	const client = createClient<Paths>({
		baseUrl,
		credentials: "include",
		// API responses are never cacheable or redirects; a redirect would
		// mean a misrouted request, so fail instead of following it.
		cache: "no-store",
		redirect: "error",
		...(fetch && { fetch }),
	});
	client.use({
		async onRequest({ request }) {
			if (isProtectedWrite(request.method)) {
				// Browsers ignore a script-set Origin and send their own; other runtimes need it.
				request.headers.set("Origin", origin);
				request.headers.set("x-csrf-token", await csrfToken(request.signal));
			}
			return request;
		},
	});
	return client;
}

/** Typed client for the entire contract; supplies Origin and CSRF proof on protected writes.
 */
export function createBackendClient(options: ClientOptions): BackendClient {
	return createTypedClient<paths>(options);
}

/** Typed client restricted to customer workspace endpoints (`/v1/*`, excluding `/v1/admin/*`). */
export function createCustomerClient(options: ClientOptions): CustomerClient {
	return createTypedClient<CustomerPaths>(options);
}

/** Typed client restricted to platform administration endpoints (`/v1/admin/*`). */
export function createAdminClient(options: ClientOptions): AdminClient {
	return createTypedClient<AdminPaths>(options);
}

export type { paths } from "./schema";
