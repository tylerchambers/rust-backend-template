import { infiniteQueryOptions } from "@tanstack/react-query";
import type { BackendClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { type WriteHeaders, writeHeaders } from "./browser";
import { nextIdCursor, workspacePageSize } from "./workspacePage";
import {
	AuthenticationError,
	type StatusCopy,
	WorkspaceHttpError,
} from "./workspaceResponse";

const sessionSchema = z
	.object({
		id: z.uuid(),
		is_current: z.boolean(),
		device_label: z.string().min(1).max(64),
		country_code: z
			.string()
			.regex(/^[A-Z]{2}$/)
			.nullable(),
		created_at: z.iso.datetime({ offset: true }),
		last_seen_at: z.iso.datetime({ offset: true }),
		expires_at: z.iso.datetime({ offset: true }),
	})
	.transform((row) => ({
		id: row.id,
		isCurrent: row.is_current,
		deviceLabel: row.device_label,
		countryCode: row.country_code,
		createdAt: row.created_at,
		lastSeenAt: row.last_seen_at,
		expiresAt: row.expires_at,
	}));
export type SessionSummary = z.output<typeof sessionSchema>;
const sessionPage = z.array(sessionSchema).max(workspacePageSize);
export const sessionListKey = ["workspace", "sessions"] as const;
export const sessionChangeKey = [...sessionListKey, "change"] as const;

const sessionCopy: StatusCopy = {
	401: "Your session has expired. Sign in again.",
	403: "The security check failed. Refresh the page and try again.",
	404: "This session is no longer available.",
	fallback: "The service did not confirm the session request.",
};

export function isSessionUnavailable(error: unknown): boolean {
	return (
		error instanceof WorkspaceHttpError &&
		(error.status === 401 || error.status === 403)
	);
}

function requireStatus(response: Response, expected: number): void {
	if (response.status === expected) return;
	throw new WorkspaceHttpError(response.status, sessionCopy);
}

export function sessionList(client: BackendClient) {
	return infiniteQueryOptions({
		queryKey: sessionListKey,
		initialPageParam: "",
		gcTime: 0,
		queryFn: async ({ pageParam, signal }) => {
			const { response, data } = await client.GET("/v1/auth/sessions", {
				params: { query: pageParam ? { after: pageParam } : {} },
				signal,
				cache: "no-store",
				redirect: "error",
			});
			requireStatus(response, 200);
			const page = sessionPage.safeParse(data);
			if (!page.success)
				throw new AuthenticationError(
					"The service returned invalid session details.",
				);
			return page.data;
		},
		getNextPageParam: (page) => nextIdCursor(page),
	});
}

export type SessionChange =
	| { kind: "revoke"; id: string; isCurrent: boolean; deviceLabel: string }
	| { kind: "revokeAll" };

export async function changeSession(
	client: BackendClient,
	change: SessionChange,
	header: WriteHeaders = writeHeaders(),
): Promise<void> {
	const options = {
		params: { header },
		parseAs: "text",
		redirect: "error",
	} as const;
	switch (change.kind) {
		case "revokeAll":
			requireStatus(
				(await client.POST("/v1/auth/sessions/revoke-all", options)).response,
				204,
			);
			break;
		case "revoke":
			requireStatus(
				(
					await client.POST("/v1/auth/sessions/{session}/revoke", {
						...options,
						params: { header, path: { session: change.id } },
					})
				).response,
				204,
			);
			break;
	}
}
