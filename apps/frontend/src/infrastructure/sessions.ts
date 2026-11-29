import { infiniteQueryOptions } from "@tanstack/react-query";
import type { BackendClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { AuthenticationError } from "./authentication";
import { type WriteHeaders, writeHeaders } from "./browser";
import { workspacePageSize } from "./workspacePage";

const sessionSchema = z
	.object({
		id: z.uuid(),
		is_current: z.boolean(),
		created_at: z.iso.datetime({ offset: true }),
		last_seen_at: z.iso.datetime({ offset: true }),
		expires_at: z.iso.datetime({ offset: true }),
	})
	.transform(({ is_current, created_at, last_seen_at, expires_at, id }) => ({
		id,
		isCurrent: is_current,
		createdAt: created_at,
		lastSeenAt: last_seen_at,
		expiresAt: expires_at,
	}));
export type SessionSummary = z.output<typeof sessionSchema>;
const sessionPage = z.array(sessionSchema).max(workspacePageSize);
export const sessionListKey = ["workspace", "sessions"] as const;
export const sessionChangeKey = [...sessionListKey, "change"] as const;

export function isSessionUnavailable(error: unknown): boolean {
	return (
		error instanceof AuthenticationError &&
		(error.status === 401 || error.status === 403)
	);
}

function requireStatus(response: Response, expected: number): void {
	if (response.status === expected) return;
	switch (response.status) {
		case 401:
			throw new AuthenticationError(
				"Your session has expired. Sign in again.",
				401,
			);
		case 403:
			throw new AuthenticationError(
				"The security check failed. Refresh the page and try again.",
				403,
			);
		case 404:
			throw new AuthenticationError(
				"This session is no longer available.",
				404,
			);
		case 429:
			throw new AuthenticationError(
				"Too many requests. Wait a moment and try again.",
				429,
			);
		default:
			throw new AuthenticationError(
				"The service did not confirm the session request.",
				response.status,
			);
	}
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
		getNextPageParam: (page) =>
			page.length === workspacePageSize ? page.at(-1)?.id : undefined,
	});
}

export type SessionChange =
	| { kind: "rotate" }
	| { kind: "revoke"; id: string; isCurrent: boolean }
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
		case "rotate":
			requireStatus(
				(await client.POST("/v1/auth/sessions/rotate", options)).response,
				204,
			);
			break;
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
