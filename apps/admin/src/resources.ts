import type { z } from "zod";
import {
	type AuditFilters,
	account,
	auditEvent,
	invitation,
	type ListScope,
	membership,
	operator,
	organization,
	project,
	type Resource,
	type Transition,
} from "./models";

export type LifecycleAction = Transition | string | null;

export type CollectionSpec<T extends Record<string, unknown>> = {
	schema: z.ZodType<T>;
	key: (row: T) => string;
};

export type EntitySpec<T extends { id: string }> = CollectionSpec<T> & {
	resource: Resource;
	noun: string;
	name: (row: T) => string;
	change: (row: T) => LifecycleAction;
};

export const operatorSessionKey = ["operator-session"] as const;

export function resourceListKey(
	scope: ListScope,
	q?: string,
	filters?: AuditFilters,
) {
	if (q === undefined && filters === undefined) {
		return ["list", scope] as const;
	}
	return ["list", scope, q ?? "", filters ?? {}] as const;
}

export function resourceDetailKey(resource: Resource, id: string) {
	return ["detail", resource, id] as const;
}

function entitySpec<T extends { id: string }>(
	resource: Resource,
	noun: string,
	schema: z.ZodType<T>,
	name: (row: NoInfer<T>) => string,
	change: (row: NoInfer<T>) => LifecycleAction,
): EntitySpec<T> {
	return {
		resource,
		noun,
		schema,
		name,
		change,
		key: (row) => row.id,
	};
}

export const accountSpec = entitySpec(
	"accounts",
	"Account",
	account,
	(row) => row.email,
	(row) => ({
		resource: "accounts",
		id: row.id,
		action: row.disabled ? "restore" : "suspend",
	}),
);

export const organizationSpec = entitySpec(
	"organizations",
	"Organization",
	organization,
	(row) => row.name,
	(row) => ({
		resource: "organizations",
		id: row.id,
		action: row.archived ? "restore" : "archive",
	}),
);

export const projectSpec = entitySpec(
	"projects",
	"Project",
	project,
	(row) => row.name,
	(row) =>
		row.organization_archived
			? "Restore the organization before changing this project."
			: {
					resource: "projects",
					id: row.id,
					version: row.version,
					action: row.archived ? "restore" : "archive",
				},
);

export const invitationSpec = entitySpec(
	"invitations",
	"Invitation",
	invitation,
	(row) => row.email,
	(row) => {
		if (row.status !== "pending") return null;
		return row.organization_archived
			? "Restore the organization before revoking this invitation."
			: { resource: "invitations", id: row.id, action: "revoke" };
	},
);

export const operatorSpec = entitySpec(
	"operators",
	"Operator",
	operator,
	(row) => row.email,
	(row) =>
		row.revoked
			? null
			: { resource: "operators", id: row.id, action: "revoke" },
);

export const accountMembershipsSpec: CollectionSpec<
	z.infer<typeof membership>
> = {
	schema: membership,
	key: (row) => row.organization_id,
};

export const organizationMembersSpec: CollectionSpec<
	z.infer<typeof membership>
> = {
	schema: membership,
	key: (row) => row.account_id,
};

export const auditSpec: CollectionSpec<z.infer<typeof auditEvent>> = {
	schema: auditEvent,
	key: (row) => row.id,
};
