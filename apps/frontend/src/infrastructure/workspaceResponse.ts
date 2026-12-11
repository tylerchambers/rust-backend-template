import {
	knownStatusMessage,
	requestMessages,
	statusMessage,
} from "@repo/ui/lib/messages";
import { CsrfUnavailableError } from "rust-backend-template-sdk";
import { z } from "zod";

/** Copy keyed by response status, with a fallback for statuses without standard copy. */
export type StatusCopy = {
	readonly [status: number]: string;
	readonly fallback?: string;
};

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

/**
 * Operation copy wins for its listed statuses; its fallback replaces only the
 * generic failure, never the standard copy for a known status.
 */
function httpErrorMessage({ status, copy }: WorkspaceHttpError): string {
	if (typeof copy === "string") return copy;
	return (
		copy?.[status] ??
		knownStatusMessage(status) ??
		copy?.fallback ??
		statusMessage(status)
	);
}

export function workspaceError(error: unknown): string {
	if (error instanceof AuthenticationError) {
		return error.message;
	}
	if (error instanceof CsrfUnavailableError) {
		return error.reason === "cookie"
			? requestMessages.cookies
			: requestMessages.insecure;
	}
	if (error instanceof WorkspaceHttpError) {
		return httpErrorMessage(error);
	}
	if (error instanceof z.ZodError) return requestMessages.unexpected;
	return requestMessages.unreachable;
}
