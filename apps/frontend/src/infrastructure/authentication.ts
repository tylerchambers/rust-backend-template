import { requestMessages } from "@repo/ui/lib/messages";
import {
	CsrfUnavailableError,
	type CustomerClient,
} from "rust-backend-template-sdk";
import { z } from "zod";
import { captchaRejectedMessage, isCaptchaRejection } from "./captcha";
import {
	AuthenticationError,
	type StatusCopy,
	WorkspaceHttpError,
	workspaceBody,
	workspaceError,
} from "./workspaceResponse";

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
export type EmailChangeProof =
	| { token: string; code?: never }
	| { code: string; token?: never };

export const signedOutEmailChange =
	"Open the link in the browser where you requested the email change. If you signed out, sign in and request a new change.";
const invalidEmailChange =
	"This link or code is invalid or has expired. Use the latest email in the browser where you requested the change.";
const confirmEmailChangeCopy: StatusCopy = {
	400: invalidEmailChange,
	401: signedOutEmailChange,
	409: "That address already belongs to an account. Your sign-in email has not changed.",
	429: "Too many confirmation attempts. Wait 15 minutes, then request a new link and code.",
	fallback: "The email change could not be confirmed. Try again.",
};

const requestSignInCopy: StatusCopy = {
	400: "Check the email address and try again.",
	422: "Check the email address and try again.",
	fallback: "The sign-in email could not be sent. Try again.",
};

const confirmSignInCopy: StatusCopy = {
	401: "This link or code is invalid or has expired. Request a new sign-in email.",
	fallback: "Sign-in could not be confirmed. Try again.",
};

export function authenticationMessage(
	error: unknown,
	fallback: string = requestMessages.unreachable,
): string {
	if (
		error instanceof AuthenticationError ||
		error instanceof WorkspaceHttpError ||
		error instanceof CsrfUnavailableError
	)
		return workspaceError(error);
	return fallback;
}

export class Authentication {
	readonly #client: CustomerClient;
	readonly #csrfToken: (signal: AbortSignal) => Promise<string>;

	/** `csrfToken` is the client's CSRF source, used to provision the cookie eagerly. */
	constructor(
		client: CustomerClient,
		csrfToken: (signal: AbortSignal) => Promise<string>,
	) {
		this.#client = client;
		this.#csrfToken = csrfToken;
	}

	async currentAccount(signal: AbortSignal): Promise<Account | null> {
		const { data, response } = await this.#client.GET("/v1/me", {
			signal,
		});
		if (response.status === 401) return null;
		if (response.status !== 200) {
			throw new WorkspaceHttpError(response.status, {
				fallback: "The service could not verify your session. Try again.",
			});
		}
		const account = accountSchema.safeParse(data);
		if (!account.success) {
			throw new AuthenticationError(requestMessages.unexpected);
		}
		// The persistent session can outlive its browser-session CSRF cookie.
		await this.#csrfToken(signal);
		return { id: account.data.user_id, email: account.data.email };
	}

	async requestSignIn(email: string, captchaToken: string): Promise<void> {
		const { response, error } = await this.#client.POST("/v1/auth/request", {
			params: { header: { "x-captcha-token": captchaToken } },
			body: { email: email.trim() },
			parseAs: "text",
		});
		if (isCaptchaRejection(response.status, error))
			throw new AuthenticationError(captchaRejectedMessage);
		if (response.status !== 202)
			throw new WorkspaceHttpError(response.status, requestSignInCopy);
	}

	async confirmSignIn(
		proof: { token: string } | { email: string; code: string },
	): Promise<void> {
		const { response } = await this.#client.POST("/v1/auth/confirm", {
			body: proof,
			parseAs: "text",
		});
		if (response.status !== 200)
			throw new WorkspaceHttpError(response.status, confirmSignInCopy);
	}

	async signOut(): Promise<void> {
		const { response } = await this.#client.POST("/v1/auth/logout", {
			parseAs: "text",
		});
		if (response.status !== 204 && response.status !== 401) {
			throw new WorkspaceHttpError(response.status, {
				fallback: "The service could not sign you out. Try again.",
			});
		}
	}

	async pendingEmailChange(
		signal: AbortSignal,
	): Promise<z.output<typeof pendingEmailChange> | null> {
		const result = await this.#client.GET("/v1/me/email", {
			signal,
		});
		return emailChangeState.parse(workspaceBody(result)).pending;
	}

	async requestEmailChange(email: string, captchaToken: string): Promise<void> {
		const { response, error } = await this.#client.POST(
			"/v1/me/email/request",
			{
				params: { header: { "x-captcha-token": captchaToken } },
				body: { email: email.trim() },
				parseAs: "text",
			},
		);
		if (isCaptchaRejection(response.status, error))
			throw new AuthenticationError(captchaRejectedMessage);
		if (response.status === 409)
			throw new WorkspaceHttpError(
				409,
				"An email change is already pending. No new link or code was sent.",
			);
		if (response.status !== 202) {
			throw this.#accountError(
				response.status,
				error,
				"Check that the new email address is valid and differs from your current one.",
			);
		}
	}

	async confirmEmailChange(proof: EmailChangeProof): Promise<void> {
		if (proof.token !== undefined && !/^[a-f0-9]{64}$/.test(proof.token))
			throw new AuthenticationError(invalidEmailChange);
		const { response } = await this.#client.POST("/v1/me/email/confirm", {
			body: proof,
			parseAs: "text",
		});
		if (response.status !== 204)
			throw new WorkspaceHttpError(response.status, confirmEmailChangeCopy);
	}

	async deletionBlockers(signal: AbortSignal): Promise<DeletionBlocker[]> {
		const result = await this.#client.GET("/v1/me/deletion-blockers", {
			signal,
		});
		if (result.response.status !== 200)
			throw new WorkspaceHttpError(result.response.status);
		return deletionBlockers.parse(result.data);
	}

	async deleteBlockingOrganization(blocker: DeletionBlocker): Promise<void> {
		const { response, error } = await this.#client.DELETE(
			"/v1/me/deletion-blockers/{organization}",
			{
				params: {
					path: { organization: blocker.id },
					query: { archived: blocker.archived },
				},
				parseAs: "text",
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
		const { response, error } = await this.#client.DELETE("/v1/me", {
			parseAs: "text",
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
		};
		return new WorkspaceHttpError(status, copy);
	}
}
