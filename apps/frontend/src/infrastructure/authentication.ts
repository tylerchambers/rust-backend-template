import type { BackendClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { type WriteHeaders, writeHeaders } from "./browser";
import {
	AuthenticationError,
	type StatusCopy,
	WorkspaceHttpError,
	workspaceBody,
	workspaceError,
} from "./workspaceResponse";

export { AuthenticationError };

export const identityQueryKey = ["identity"] as const;

const accountSchema = z.object({ user_id: z.uuid(), email: z.string().min(1) });
const pendingEmailChange = z
	.object({
		email: z.string().min(1),
		expires_at: z.iso.datetime({ offset: true }),
		requested_in_this_session: z.boolean(),
	})
	.transform(({ email, expires_at, requested_in_this_session }) => ({
		email,
		expiresAt: expires_at,
		requestedInThisSession: requested_in_this_session,
	}));
const emailChangeState = z.object({ pending: pendingEmailChange.nullable() });
const deletionBlocker = z
	.object({
		id: z.uuid(),
		name: z.string().min(1),
		archived: z.boolean(),
		only_member: z.boolean(),
	})
	.transform(({ id, name, archived, only_member }) => ({
		id,
		name,
		archived,
		onlyMember: only_member,
	}));
const deletionBlockers = z.array(deletionBlocker);
export type DeletionBlocker = z.output<typeof deletionBlocker>;

export type Account = { id: string; email: string };

const requestSignInCopy: StatusCopy = {
	400: "Check the email address and try again.",
	422: "Check the email address and try again.",
	429: "Too many requests. Wait a little before requesting another email.",
	fallback: "The sign-in email could not be sent. Please try again.",
};

const confirmSignInCopy: StatusCopy = {
	401: "This link or code is invalid or has expired. Request a new sign-in email.",
	429: "Too many requests. Wait a little before trying again.",
	fallback: "Sign-in could not be confirmed. Please try again.",
};

export function authenticationMessage(
	error: unknown,
	fallback = "The service could not be reached. Check your connection and try again.",
): string {
	if (
		error instanceof AuthenticationError ||
		error instanceof WorkspaceHttpError
	)
		return workspaceError(error);
	return fallback;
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
			throw new WorkspaceHttpError(
				response.status,
				"The service could not verify your session.",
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

	async requestSignIn(email: string): Promise<void> {
		const header = await this.prepareWrite();
		const { response } = await this.#client.POST("/v1/auth/request", {
			params: { header },
			body: { email: email.trim() },
			parseAs: "text",
			redirect: "error",
		});
		if (response.status !== 202)
			throw new WorkspaceHttpError(response.status, requestSignInCopy);
	}

	async confirmSignIn(
		proof: { token: string } | { email: string; code: string },
	): Promise<void> {
		const header = await this.prepareWrite();
		const { response } = await this.#client.POST("/v1/auth/confirm", {
			params: { header },
			body: proof,
			parseAs: "text",
			redirect: "error",
		});
		if (response.status !== 200)
			throw new WorkspaceHttpError(response.status, confirmSignInCopy);
	}

	async signOut(): Promise<void> {
		const header = await this.prepareWrite();
		const { response } = await this.#client.POST("/v1/auth/logout", {
			params: { header },
			parseAs: "text",
			redirect: "error",
		});
		if (response.status !== 204 && response.status !== 401) {
			throw new WorkspaceHttpError(
				response.status,
				"The service could not sign you out. Please try again.",
			);
		}
	}

	async pendingEmailChange(
		signal: AbortSignal,
	): Promise<z.output<typeof pendingEmailChange> | null> {
		const result = await this.#client.GET("/v1/me/email", {
			cache: "no-store",
			redirect: "error",
			signal,
		});
		return emailChangeState.parse(workspaceBody(result)).pending;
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
		if (response.status === 409)
			throw new WorkspaceHttpError(
				409,
				"An email change is already pending. No new code was sent.",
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
			throw new WorkspaceHttpError(
				409,
				"That address already belongs to an account. Your sign-in email has not changed.",
			);
		if (response.status !== 204) {
			throw this.#accountError(
				response.status,
				error,
				"This code is invalid or has expired. Use the code sent to the pending address in the browser where you requested it.",
			);
		}
	}

	async deletionBlockers(signal: AbortSignal): Promise<DeletionBlocker[]> {
		const result = await this.#client.GET("/v1/me/deletion-blockers", {
			cache: "no-store",
			redirect: "error",
			signal,
		});
		if (result.response.status !== 200)
			throw new WorkspaceHttpError(result.response.status);
		return deletionBlockers.parse(result.data);
	}

	async deleteBlockingOrganization(blocker: DeletionBlocker): Promise<void> {
		const header = await this.prepareWrite();
		const { response, error } = await this.#client.DELETE(
			"/v1/me/deletion-blockers/{organization}",
			{
				params: {
					header,
					path: { organization: blocker.id },
					query: { archived: blocker.archived },
				},
				parseAs: "text",
				redirect: "error",
			},
		);
		if (response.status === 409 || response.status === 404)
			throw new WorkspaceHttpError(
				response.status,
				"The organization changed. Review the list before trying again.",
			);
		if (response.status !== 204)
			throw this.#accountError(
				response.status,
				error,
				"The organization could not be deleted.",
			);
	}

	async deleteAccount(): Promise<void> {
		const header = await this.prepareWrite();
		const { response, error } = await this.#client.DELETE("/v1/me", {
			params: { header },
			parseAs: "text",
			redirect: "error",
		});
		if (response.status === 409)
			throw new WorkspaceHttpError(
				409,
				"Review your organizations before deleting your account.",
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
	): WorkspaceHttpError {
		if (
			status === 403 &&
			z.object({ code: z.literal("recent_sign_in_required") }).safeParse(error)
				.success
		) {
			return new WorkspaceHttpError(
				status,
				"Sign out and sign in again, then retry within 10 minutes.",
			);
		}
		const copy: StatusCopy = {
			400: invalid,
			422: invalid,
			401: "Your session has expired. Sign in again.",
			403: "Refresh the page and try again.",
			429: "Too many requests. Wait before trying again.",
			fallback: "The request could not be completed. Please try again.",
		};
		return new WorkspaceHttpError(status, copy);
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
					throw new WorkspaceHttpError(
						response.status,
						"The service could not prepare a secure request. Please try again.",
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
