import type { BackendClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { type WriteHeaders, writeHeaders } from "./browser";

export const identityQueryKey = ["identity"] as const;

const accountSchema = z.object({ user_id: z.uuid(), email: z.string().min(1) });

export type Account = { id: string; email: string };

/** Only errors with deliberate, public-facing copy may be shown in the gate. */
export class AuthenticationError extends Error {
	readonly status: number | undefined;

	constructor(message: string, status?: number) {
		super(message);
		this.status = status;
	}
}

export function authenticationMessage(
	error: unknown,
	fallback = "The service could not be reached. Check your connection and try again.",
): string {
	return error instanceof AuthenticationError ? error.message : fallback;
}

type CsrfBootstrap = {
	controller: AbortController;
	promise: Promise<void>;
	waiters: number;
};

export class Authentication {
	readonly #client: BackendClient;
	readonly #headers: () => WriteHeaders;
	#csrfBootstrap: CsrfBootstrap | null = null;

	constructor(
		client: BackendClient,
		headers: () => WriteHeaders = writeHeaders,
	) {
		this.#client = client;
		this.#headers = headers;
	}

	async currentAccount(signal: AbortSignal): Promise<Account | null> {
		const { data, response } = await this.#client.GET("/v1/me", {
			cache: "no-store",
			redirect: "error",
			signal,
		});
		if (response.status === 401) return null;
		if (response.status !== 200) {
			throw new AuthenticationError(
				"The service could not verify your session.",
				response.status,
			);
		}
		const account = accountSchema.safeParse(data);
		if (!account.success) {
			throw new AuthenticationError(
				"The service returned invalid account details.",
			);
		}
		// The persistent session can outlive its browser-session CSRF cookie.
		await this.prepareWrite(signal);
		return { id: account.data.user_id, email: account.data.email };
	}

	async requestLink(email: string): Promise<void> {
		const header = await this.prepareWrite();
		const { response } = await this.#client.POST("/v1/auth/request", {
			params: { header },
			body: { email: email.trim() },
			parseAs: "text",
			redirect: "error",
		});
		switch (response.status) {
			case 202:
				return;
			case 400:
			case 422:
				throw new AuthenticationError(
					"Check the email address and try again.",
					response.status,
				);
			case 429:
				throw new AuthenticationError(
					"Too many requests. Wait a little before requesting another link.",
					response.status,
				);
			default:
				throw new AuthenticationError(
					"The sign-in link could not be requested. Please try again.",
					response.status,
				);
		}
	}

	async confirmLink(token: string): Promise<void> {
		const header = await this.prepareWrite();
		const { response } = await this.#client.POST("/v1/auth/confirm", {
			params: { header },
			body: { token },
			parseAs: "text",
			redirect: "error",
		});
		switch (response.status) {
			case 200:
				return;
			case 401:
				throw new AuthenticationError(
					"This sign-in link is invalid or has expired. Request a new link.",
					response.status,
				);
			case 429:
				throw new AuthenticationError(
					"Too many requests. Wait a little before trying again.",
					response.status,
				);
			default:
				throw new AuthenticationError(
					"Sign-in could not be confirmed. Please try again.",
					response.status,
				);
		}
	}

	async signOut(): Promise<void> {
		const header = await this.prepareWrite();
		const { response } = await this.#client.POST("/v1/auth/logout", {
			params: { header },
			parseAs: "text",
			redirect: "error",
		});
		if (response.status !== 204 && response.status !== 401) {
			throw new AuthenticationError(
				"The service could not sign you out. Please try again.",
				response.status,
			);
		}
	}

	async requestEmailChange(email: string): Promise<void> {
		const header = await this.prepareWrite();
		const { response, error } = await this.#client.POST(
			"/v1/me/email/request",
			{
				params: { header },
				body: { email: email.trim() },
				parseAs: "text",
				redirect: "error",
			},
		);
		if (response.status !== 202) {
			throw this.#accountError(
				response.status,
				error,
				"Check that the new email address is valid and differs from your current one.",
			);
		}
	}

	async confirmEmailChange(token: string): Promise<void> {
		const header = await this.prepareWrite();
		const { response, error } = await this.#client.POST(
			"/v1/me/email/confirm",
			{
				params: { header },
				body: { token: token.trim() },
				parseAs: "text",
				redirect: "error",
			},
		);
		if (response.status === 409)
			throw new AuthenticationError(
				"That address already belongs to an account. Your sign-in email has not changed.",
				409,
			);
		if (response.status !== 204) {
			throw this.#accountError(
				response.status,
				error,
				"This code is invalid, expired, or was requested in a different session. Request a new code in this browser.",
			);
		}
	}

	async deleteAccount(): Promise<void> {
		const header = await this.prepareWrite();
		const { response, error } = await this.#client.DELETE("/v1/me", {
			params: { header },
			parseAs: "text",
			redirect: "error",
		});
		if (response.status === 409)
			throw new AuthenticationError(
				"Make another active member an administrator or delete the organization before deleting your account.",
				409,
			);
		if (response.status !== 204) {
			throw this.#accountError(
				response.status,
				error,
				"The account could not be deleted.",
			);
		}
	}

	#accountError(
		status: number,
		error: unknown,
		invalid: string,
	): AuthenticationError {
		if (
			status === 403 &&
			z.object({ code: z.literal("recent_sign_in_required") }).safeParse(error)
				.success
		) {
			return new AuthenticationError(
				"Sign out and sign in again using a new email link, then retry within 10 minutes.",
				status,
			);
		}
		switch (status) {
			case 400:
			case 422:
				return new AuthenticationError(invalid, status);
			case 401:
				return new AuthenticationError(
					"Your session has expired. Sign in again.",
					status,
				);
			case 403:
				return new AuthenticationError(
					"Refresh the page and try again.",
					status,
				);
			case 429:
				return new AuthenticationError(
					"Too many requests. Wait before trying again.",
					status,
				);
			default:
				return new AuthenticationError(
					"The request could not be completed. Please try again.",
					status,
				);
		}
	}

	async prepareWrite(signal?: AbortSignal): Promise<WriteHeaders> {
		signal?.throwIfAborted();
		let header = this.#headers();
		if (header["x-csrf-token"].length === 64) return header;

		await this.#bootstrapCsrf(signal);
		header = this.#headers();
		if (header["x-csrf-token"].length !== 64) {
			throw new AuthenticationError("Allow cookies for this site to continue.");
		}
		return header;
	}

	async #bootstrapCsrf(signal?: AbortSignal): Promise<void> {
		let bootstrap = this.#csrfBootstrap;
		if (!bootstrap) {
			const controller = new AbortController();
			const promise = (async () => {
				// This GET sets a cookie. Its scanner-safe HTML is never rendered or executed here.
				const { response } = await this.#client.GET("/v1/auth/confirmation", {
					parseAs: "text",
					cache: "no-store",
					redirect: "error",
					signal: controller.signal,
				});
				if (response.status !== 200) {
					throw new AuthenticationError(
						"The service could not prepare a secure request. Please try again.",
						response.status,
					);
				}
			})().finally(() => {
				if (this.#csrfBootstrap === bootstrap) {
					this.#csrfBootstrap = null;
				}
			});
			bootstrap = { controller, promise, waiters: 0 };
			this.#csrfBootstrap = bootstrap;
		}
		bootstrap.waiters += 1;
		let released = false;
		const release = (reason?: unknown): void => {
			if (released) return;
			released = true;
			bootstrap.waiters -= 1;
			if (bootstrap.waiters === 0 && reason !== undefined) {
				bootstrap.controller.abort(reason);
			}
		};
		if (!signal) {
			try {
				await bootstrap.promise;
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
			bootstrap.promise.then(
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
