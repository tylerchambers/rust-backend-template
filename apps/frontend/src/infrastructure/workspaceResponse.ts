import { CsrfUnavailableError } from "rust-backend-template-sdk";
import { z } from "zod";

/** Copy keyed by response status, with a fallback for any status not listed. */
export type StatusCopy = {
	readonly [status: number]: string;
	readonly fallback?: string;
};

const statusMessages: Readonly<Record<number, string>> = {
	400: "The server could not accept this request. Check the details and try again.",
	401: "Your session has expired. Sign in again to continue.",
	403: "You don’t have permission to perform this action.",
	404: "This item no longer exists or is not available to you.",
	409: "This request conflicts with the current state. Refresh and review the details.",
	422: "The server could not accept this request. Check the details and try again.",
	429: "Too many requests. Wait a moment before trying again.",
};

const fallbackMessage =
	"The request could not be completed. Check your connection and try again.";

export class WorkspaceHttpError extends Error {
	constructor(
		readonly status: number,
		readonly copy?: string | StatusCopy,
	) {
		super(`Workspace request failed (${status})`);
	}
}

/**
 * Errors with deliberate, public-facing copy that do not come from an HTTP
 * status (validation failures and client-side prerequisites).
 */
export class AuthenticationError extends Error {}

export function requireStatus(
	response: Response,
	expected: number,
	copy?: string | StatusCopy,
): void {
	if (response.status === expected) return;
	throw new WorkspaceHttpError(response.status, copy);
}

export function workspaceBody(
	result: {
		response: Response;
		data?: unknown;
	},
	copy?: string | StatusCopy,
): unknown {
	if (!result.response.ok)
		throw new WorkspaceHttpError(result.response.status, copy);
	return result.data;
}

export function isForbidden(error: unknown): boolean {
	return error instanceof WorkspaceHttpError && error.status === 403;
}

export function isVersionConflict(error: unknown): boolean {
	return error instanceof WorkspaceHttpError && error.status === 409;
}

export function isWorkspaceUnavailableToUser(error: unknown): boolean {
	return (
		error instanceof WorkspaceHttpError &&
		(error.status === 401 || error.status === 403 || error.status === 404)
	);
}

function httpErrorMessage(error: WorkspaceHttpError): string | undefined {
	const { copy } = error;
	if (typeof copy === "string") return copy;
	return copy?.[error.status] ?? copy?.fallback;
}

export function workspaceError(error: unknown): string {
	if (error instanceof AuthenticationError) {
		return error.message;
	}
	if (error instanceof CsrfUnavailableError) {
		return error.reason === "cookie"
			? "Allow cookies for this site to continue."
			: "The service could not prepare a secure request. Please try again.";
	}
	if (error instanceof WorkspaceHttpError) {
		return (
			httpErrorMessage(error) ?? statusMessages[error.status] ?? fallbackMessage
		);
	}
	if (error instanceof z.ZodError)
		return "The server returned unexpected workspace data.";
	return fallbackMessage;
}
