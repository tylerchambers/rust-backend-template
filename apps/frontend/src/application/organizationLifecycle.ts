import type { QueryClient } from "@tanstack/react-query";
import type { BackendClient } from "rust-backend-template-sdk";
import { auditEventsKey } from "../infrastructure/audit";
import type { WriteHeaders } from "../infrastructure/browser";
import {
	invitationListKey,
	receivedInvitationsKey,
} from "../infrastructure/invitations";
import { memberListKey } from "../infrastructure/members";
import {
	deleteOrganization,
	leaveOrganization,
	organizationDetailKey,
	organizationListKey,
	renameOrganization,
} from "../infrastructure/organizations";
import {
	organizationProjectDetailPrefix,
	projectListKey,
} from "../infrastructure/projects";

export type OrganizationAction =
	| { kind: "rename"; name: string }
	| { kind: "leave" }
	| { kind: "delete" };

export async function refreshAfterMembershipLoss(
	cache: QueryClient,
	organizationId: string,
): Promise<void> {
	for (const queryKey of [
		memberListKey(organizationId),
		invitationListKey(organizationId),
		auditEventsKey(organizationId),
		projectListKey(organizationId),
		organizationProjectDetailPrefix(organizationId),
	]) {
		cache.removeQueries({ queryKey });
	}
	await Promise.all([
		cache.invalidateQueries({ queryKey: organizationListKey }),
		cache.invalidateQueries({ queryKey: receivedInvitationsKey }),
	]);
}

export async function applyOrganizationChange(
	client: BackendClient,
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
			cache.invalidateQueries({ queryKey: auditEventsKey(organizationId) }),
		]);
		return;
	}
	if (action.kind === "leave")
		await leaveOrganization(client, organizationId, header);
	else await deleteOrganization(client, organizationId, header);
	await refreshAfterMembershipLoss(cache, organizationId);
	cache.removeQueries({ queryKey: detailKey });
}
