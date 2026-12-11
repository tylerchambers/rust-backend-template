import {
	knownStatusMessage,
	requestMessages,
	statusMessage,
} from "@repo/ui/lib/messages";
import {
	type AdminClient,
	API_PAGE_SIZE,
	CsrfUnavailableError,
} from "rust-backend-template-sdk";
import { z } from "zod";
import {
	type AuditFilters,
	auditReason,
	type ListScope,
	type Operator,
	operator,
	type Resource,
	type Transition,
} from "./models";

export class AdminError extends Error {
	constructor(
		message: string,
		readonly status?: number,
		options?: ErrorOptions,
	) {
		super(message, options);
	}
}

export class ChangeError extends AdminError {
	constructor(
		readonly outcome: "unknown" | "rejected",
		message: string,
		status?: number,
		options?: ErrorOptions,
	) {
		super(message, status, options);
	}
}

export function errorMessage(error: unknown): string {
	if (error instanceof AdminError) return error.message;
	if (error instanceof CsrfUnavailableError) {
		if (error.reason === "cookie") return requestMessages.cookies;
		return error.status === undefined
			? requestMessages.insecure
			: statusMessage(error.status);
	}
	if (error instanceof z.ZodError) return requestMessages.unexpected;
	return requestMessages.unreachable;
}

function readStringField(row: unknown, key: string): string | undefined {
	if (typeof row !== "object" || row === null || !Object.hasOwn(row, key)) {
		return undefined;
	}
	const value = (row as Record<string, unknown>)[key];
	return typeof value === "string" ? value : undefined;
}

const unknownOutcome =
	"The change may have been applied. Refresh the record or check the audit log before trying again.";

export function conflictMessage(change: Transition): string {
	switch (change.resource) {
		case "projects":
			return "The project has changed or its organization is archived. Close this dialog, refresh the details, and review the current version before trying again.";
		case "operators":
			return "The last active operator cannot be revoked. Provision another operator first, or refresh to check current access.";
		case "accounts":
			return "The account status could not be changed. An organization cannot lose its last active admin. Review its memberships and current status.";
		case "invitations":
			return "Only a pending invitation in an active organization can be revoked. Refresh to review its status.";
		case "organizations":
			return "The organization has changed. Refresh to review its current status.";
	}
}

export class AdminApi {
	constructor(private readonly client: AdminClient) {}

	private check(
		response: Response,
		expected: number,
		messages: Readonly<Record<number, string>> = {},
	): void {
		if (response.status !== expected)
			throw new AdminError(
				messages[response.status] ?? statusMessage(response.status),
				response.status,
			);
	}

	async me(signal: AbortSignal): Promise<Operator | null> {
		const { response, data } = await this.client.GET("/v1/admin/me", {
			signal,
		});
		if (response.status === 401) return null;
		this.check(response, 200);
		return operator.parse(data);
	}

	async requestCode(email: string): Promise<void> {
		const { response } = await this.client.POST("/v1/admin/auth/request", {
			body: { email: email.trim() },
			parseAs: "text",
		});
		this.check(response, 202);
	}

	async confirmCode(email: string, code: string): Promise<void> {
		const { response } = await this.client.POST("/v1/admin/auth/confirm", {
			body: { email: email.trim(), code },
			parseAs: "text",
		});
		this.check(response, 204, {
			401: "This code is invalid or has expired. Request a new code.",
		});
	}

	async logout(): Promise<void> {
		const { response } = await this.client.POST("/v1/admin/auth/logout", {
			parseAs: "text",
		});
		if (response.status !== 401) this.check(response, 204);
	}

	async list<T>(
		scope: ListScope,
		query: AuditFilters & { q?: string; after?: string },
		schema: z.ZodType<T>,
		signal: AbortSignal,
	): Promise<T[]> {
		const options = { signal } as const;
		const result =
			"id" in scope
				? await this.client.GET(
						scope.resource === "memberships"
							? "/v1/admin/accounts/{id}/memberships"
							: "/v1/admin/organizations/{id}/members",
						{ ...options, params: { path: { id: scope.id }, query } },
					)
				: await this.client.GET(`/v1/admin/${scope.resource}`, {
						...options,
						params: {
							query: {
								...query,
								...("organization" in scope && {
									organization: scope.organization,
								}),
							},
						},
					});
		this.check(result.response, 200);
		const page = schema.array().max(API_PAGE_SIZE).parse(result.data);
		const expected =
			"id" in scope
				? scope.id
				: "organization" in scope
					? scope.organization
					: undefined;
		if (expected) {
			const key =
				scope.resource === "memberships" ? "account_id" : "organization_id";
			if (page.some((row) => readStringField(row, key) !== expected)) {
				throw new AdminError(
					"The service returned records outside the requested collection.",
				);
			}
		}
		return page;
	}

	async detail<T extends { id: string }>(
		resource: Resource,
		id: string,
		schema: z.ZodType<T>,
		signal: AbortSignal,
	): Promise<T> {
		const result = await this.client.GET(`/v1/admin/${resource}/{id}`, {
			signal,
			params: { path: { id } },
		});
		this.check(result.response, 200);
		const row = schema.parse(result.data);
		if (row.id !== id)
			throw new AdminError(
				"The service returned a different resource than the one requested.",
			);
		return row;
	}

	// Only classify failures after dispatch here. Validation precedes the POST,
	// and the client's CSRF source fails before sending, so neither can have
	// applied the change.
	private async finishChange(
		request: Promise<{ response: Response }>,
		messages: Readonly<Record<number, string>>,
	): Promise<void> {
		let response: Response;
		try {
			({ response } = await request);
		} catch (cause) {
			if (cause instanceof CsrfUnavailableError) throw cause;
			throw new ChangeError("unknown", unknownOutcome, undefined, { cause });
		}
		const status = response.status;
		if (status === 204) return;
		const rejection = messages[status] ?? knownStatusMessage(status);
		if (rejection) throw new ChangeError("rejected", rejection, status);
		throw new ChangeError("unknown", unknownOutcome, status);
	}

	async change(change: Transition, input: string): Promise<void> {
		const reason = auditReason.parse(input);
		const params = { path: { id: change.id } };
		const options = { params, parseAs: "text" } as const;
		const request =
			change.resource === "projects"
				? this.client.POST(`/v1/admin/projects/{id}/${change.action}`, {
						...options,
						body: { reason, version: change.version },
					})
				: this.client.POST(changePath(change), {
						...options,
						body: { reason },
					});
		await this.finishChange(request, {
			409: conflictMessage(change),
			...(change.resource === "invitations" && {
				404: "This invitation is no longer pending or no longer exists. Refresh to review its status.",
			}),
		});
	}

	async provision(email: string, input: string): Promise<void> {
		const body = { email: email.trim(), reason: auditReason.parse(input) };
		const request = this.client.POST("/v1/admin/operators", {
			body,
			parseAs: "text",
		});
		await this.finishChange(request, {
			409: "This address already has operator access. Search Operators to review the record.",
		});
	}
}

function changePath(change: Exclude<Transition, { resource: "projects" }>) {
	switch (change.resource) {
		case "accounts":
			return `/v1/admin/accounts/{id}/${change.action}` as const;
		case "organizations":
			return `/v1/admin/organizations/{id}/${change.action}` as const;
		default:
			return `/v1/admin/${change.resource}/{id}/revoke` as const;
	}
}
