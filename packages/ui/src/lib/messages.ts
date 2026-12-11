/**
 * Standard user-facing request copy shared by every browser app, so the same
 * failure reads the same everywhere. Apps override only operation-specific
 * outcomes (for example, an invalid sign-in code).
 */
export const requestMessages = {
	invalid:
		"The request could not be accepted. Check the details and try again.",
	expired: "Your session has expired. Sign in again to continue.",
	forbidden: "This request was not allowed. Refresh the page and try again.",
	missing: "This item no longer exists or is not available to you.",
	conflict: "This item has changed. Refresh and review its current state.",
	rateLimited: "Too many requests. Wait a moment and try again.",
	failed: "The service could not complete this request. Try again.",
	unreachable:
		"The service could not be reached. Check your connection and try again.",
	unexpected: "The service returned an unexpected response. Try again.",
	cookies: "Allow cookies for this site to continue.",
	insecure: "The service could not prepare a secure request. Try again.",
} as const;

/** Copy for a status whose meaning is definite, or undefined (for example, a 5xx). */
export function knownStatusMessage(status: number): string | undefined {
	switch (status) {
		case 400:
		case 422:
			return requestMessages.invalid;
		case 401:
			return requestMessages.expired;
		case 403:
			return requestMessages.forbidden;
		case 404:
			return requestMessages.missing;
		case 409:
			return requestMessages.conflict;
		case 429:
			return requestMessages.rateLimited;
		default:
			return undefined;
	}
}

export function statusMessage(status: number): string {
	return knownStatusMessage(status) ?? requestMessages.failed;
}
