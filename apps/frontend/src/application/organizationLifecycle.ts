import {
	type QueryClient,
	useMutation,
	useQueryClient,
} from "@tanstack/react-query";
import type { CustomerClient } from "rust-backend-template-sdk";
import type { WriteHeaders } from "../infrastructure/browser";
import {
	invitationListKey,
	receivedInvitationsKey,
} from "../infrastructure/invitations";
import { memberListKey } from "../infrastructure/members";
import { notificationPrefix } from "../infrastructure/notifications";
import {
	changeOrganizationArchive,
	createOrganization,
	leaveOrganization,
	organizationDetailKey,
	organizationListKey,
	renameOrganization,
} from "../infrastructure/organizations";
import {
	organizationProjectDetailPrefix,
	projectListKey,
} from "../infrastructure/projects";
import { useBackend } from "./backend";

export type OrganizationAction =
	| { kind: "rename"; name: string }
	| { kind: "leave" }
	| { kind: "archive" }
	| { kind: "restore" };

export async function refreshAfterMembershipLoss(
	cache: QueryClient,
	organizationId: string,
): Promise<void> {
	for (const queryKey of [
		memberListKey(organizationId),
		invitationListKey(organizationId),
		projectListKey(organizationId),
		organizationProjectDetailPrefix(organizationId),
	]) {
		cache.removeQueries({ queryKey });
	}
	await Promise.all([
		cache.invalidateQueries({ queryKey: organizationListKey }),
		cache.invalidateQueries({ queryKey: receivedInvitationsKey }),
		cache.invalidateQueries({ queryKey: notificationPrefix }),
	]);
}

export async function applyOrganizationChange(
	client: CustomerClient,
	cache: QueryClient,
	organizationId: string,
	action: OrganizationAction,
	header?: WriteHeaders,
): Promise<void> {
	const detailKey = organizationDetailKey(organizationId);
	if (action.kind === "rename") {
		await renameOrganization(client, organizationId, action.name, header);
		await Promise.all([
			cache.invalidateQueries({ queryKey: detailKey }),
			cache.invalidateQueries({ queryKey: organizationListKey }),
			cache.invalidateQueries({ queryKey: receivedInvitationsKey }),
			cache.invalidateQueries({ queryKey: notificationPrefix }),
		]);
		return;
	}
	if (action.kind === "leave")
		await leaveOrganization(client, organizationId, header);
	else
		await changeOrganizationArchive(
			client,
			organizationId,
			action.kind,
			header,
		);
	await refreshAfterMembershipLoss(cache, organizationId);
	cache.removeQueries({ queryKey: detailKey });
}

export async function applyOrganizationCreation(
	client: CustomerClient,
	cache: QueryClient,
	name: string,
): Promise<string> {
	const id = await createOrganization(client, name);
	await cache.invalidateQueries({ queryKey: organizationListKey });
	return id;
}

export function useOrganizationCreation() {
	const client = useBackend();
	const cache = useQueryClient();
	return useMutation({
		mutationFn: (name: string) =>
			applyOrganizationCreation(client, cache, name),
	});
}

export function useOrganizationChange() {
	const client = useBackend();
	const cache = useQueryClient();
	return (organizationId: string, action: OrganizationAction): Promise<void> =>
		applyOrganizationChange(client, cache, organizationId, action);
}
