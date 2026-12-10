import {
	type AdminClient,
	API_PAGE_SIZE,
	CsrfBootstrapper,
	isValidCsrfToken,
	parseCsrfCookie,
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

export { parseCsrfCookie as csrfCookie };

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
	if (error instanceof z.ZodError)
		return "The server returned unexpected administrative data.";
	return "The service could not be reached. Check your connection and try again.";
}

function readStringField(row: unknown, key: string): string | undefined {
	if (typeof row !== "object" || row === null || !Object.hasOwn(row, key)) {
		return undefined;
	}
	const value = (row as Record<string, unknown>)[key];
	return typeof value === "string" ? value : undefined;
}

const statusMessages: Readonly<Record<number, string>> = {
	400: "The server could not accept the request. Review the details and try again.",
	401: "Your operator session has expired. Sign in again to continue.",
	403: "This request is not permitted. Refresh the page and try again.",
	404: "This resource no longer exists or is unavailable.",
	409: "The resource has changed. Refresh and review its current state.",
	422: "The server could not accept the request. Review the details and try again.",
	429: "Too many requests. Wait a moment before trying again.",
};

const unknownOutcome =
	"The change may have been applied. Refresh the record or check the audit log before trying again.";

export function conflictMessage(change: Transition): string {
	switch (change.resource) {
		case "projects":
			return "The project has changed or its organization is archived. Close this dialog, refresh the details, and review the current version before trying again.";
		case "operators":
			return "The final active platform administrator cannot be revoked. Provision another operator first, or refresh to check current access.";
		case "accounts":
			return "The account status could not be changed. A tenant cannot lose its last active administrator. Review its memberships and current status.";
		case "invitations":
			return "Only a pending invitation in an active organization can be revoked. Refresh to review its status.";
		case "organizations":
			return "The organization has changed. Refresh to review its current status.";
	}
}

export class AdminApi {
	readonly #csrfBootstrap: CsrfBootstrapper;

	constructor(
		private readonly client: AdminClient,
		private readonly origin: string,
		private readonly csrf: () => string,
	) {
		this.#csrfBootstrap = new CsrfBootstrapper(async (signal) => {
			const { response } = await this.client.GET(
				"/v1/admin/auth/confirmation",
				{
					parseAs: "text",
					cache: "no-store",
					redirect: "error",
					signal,
				},
			);
			this.check(response, 200);
		});
	}

	private check(
		response: Response,
		expected: number,
		messages: Readonly<Record<number, string>> = {},
	): void {
		if (response.status !== expected)
			throw new AdminError(
				messages[response.status] ??
					statusMessages[response.status] ??
					"The service could not complete this request. Please try again.",
				response.status,
			);
	}

	private async headers(signal?: AbortSignal) {
		if (!isValidCsrfToken(this.csrf())) {
			await this.#csrfBootstrap.run(signal);
		}
		const token = this.csrf();
		if (!isValidCsrfToken(token))
			throw new AdminError("Allow cookies for this site to continue.");
		return { Origin: this.origin, "x-csrf-token": token };
	}

	async me(signal: AbortSignal): Promise<Operator | null> {
		const { response, data } = await this.client.GET("/v1/admin/me", {
			signal,
			cache: "no-store",
			redirect: "error",
		});
		if (response.status === 401) return null;
		this.check(response, 200);
		return operator.parse(data);
	}

	async requestCode(email: string): Promise<void> {
		const { response } = await this.client.POST("/v1/admin/auth/request", {
			params: { header: await this.headers() },
			body: { email: email.trim() },
			redirect: "error",
			parseAs: "text",
		});
		this.check(response, 202);
	}

	async confirmCode(email: string, code: string): Promise<void> {
		const { response } = await this.client.POST("/v1/admin/auth/confirm", {
			params: { header: await this.headers() },
			body: { email: email.trim(), code },
			redirect: "error",
			parseAs: "text",
		});
		this.check(response, 204, {
			401: "The code is invalid or expired. Request a new code and try again.",
		});
	}

	async logout(): Promise<void> {
		const { response } = await this.client.POST("/v1/admin/auth/logout", {
			params: { header: await this.headers() },
			redirect: "error",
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
		const options = { signal, redirect: "error", cache: "no-store" } as const;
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
			redirect: "error",
			cache: "no-store",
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

	// Only classify failures after dispatch here. Validation and CSRF preparation
	// happen before a POST and cannot have applied the change.
	private async finishChange(
		request: Promise<{ response: Response }>,
		messages: Readonly<Record<number, string>>,
	): Promise<void> {
		let response: Response;
		try {
			({ response } = await request);
		} catch (cause) {
			throw new ChangeError("unknown", unknownOutcome, undefined, { cause });
		}
		const status = response.status;
		if (status === 204) return;
		const rejection = messages[status] ?? statusMessages[status];
		if (rejection) throw new ChangeError("rejected", rejection, status);
		throw new ChangeError("unknown", unknownOutcome, status);
	}

	async change(change: Transition, input: string): Promise<void> {
		const reason = auditReason.parse(input);
		const params = { path: { id: change.id }, header: await this.headers() };
		const options = { params, redirect: "error", parseAs: "text" } as const;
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

	async recoverSso(organization: string, input: string): Promise<void> {
		const reason = auditReason.parse(input);
		const request = this.client.POST(
			"/v1/admin/organizations/{organization}/sso/recover",
			{
				params: { path: { organization }, header: await this.headers() },
				body: { reason },
				redirect: "error",
				parseAs: "text",
			},
		);
		await this.finishChange(request, {});
	}

	async provision(email: string, input: string): Promise<void> {
		const body = { email: email.trim(), reason: auditReason.parse(input) };
		const request = this.client.POST("/v1/admin/operators", {
			params: { header: await this.headers() },
			body,
			redirect: "error",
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
