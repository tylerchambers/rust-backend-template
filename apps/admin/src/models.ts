import { z } from "zod";

export const resourceNames = [
	"accounts",
	"organizations",
	"projects",
	"invitations",
	"operators",
] as const;
export const resourceName = z.enum(resourceNames);
export type Resource = z.infer<typeof resourceName>;
export type Collection = Resource | "audit-log";

const id = z.uuid();
const timestamp = z.iso.datetime({ offset: true });
const email = z.string().min(1);
const owner = { organization_id: id, organization_name: z.string() };
export const account = z.object({
	id,
	email,
	disabled: z.boolean(),
	verified_at: timestamp,
});
export const organization = z.object({
	id,
	name: z.string(),
	archived: z.boolean(),
});
export const project = z.object({
	id,
	...owner,
	organization_archived: z.boolean(),
	name: z.string(),
	archived: z.boolean(),
	version: z.int().nonnegative(),
});
export const invitation = z.object({
	id,
	...owner,
	organization_archived: z.boolean(),
	email,
	is_admin: z.boolean(),
	status: z.enum(["pending", "expired", "accepted", "revoked", "declined"]),
	expires_at: timestamp,
});
export const operator = z.object({
	id,
	email,
	revoked: z.boolean(),
	created_at: timestamp,
});
export type Operator = z.infer<typeof operator>;
export const membership = z.object({
	...owner,
	account_id: id,
	email,
	disabled: z.boolean(),
	is_admin: z.boolean(),
});
export const auditEvent = z.object({
	id,
	operator_id: id,
	action: z.string(),
	resource_type: z.string(),
	target_id: id,
	organization_id: id.nullable(),
	occurred_at: timestamp,
	correlation_id: id,
	reason: z.string(),
	reviewed_version: z.int().nonnegative().nullable(),
});

export type Transition =
	| { resource: "accounts"; id: string; action: "suspend" | "restore" }
	| { resource: "organizations"; id: string; action: "archive" | "restore" }
	| {
			resource: "projects";
			id: string;
			action: "archive" | "restore";
			version: number;
	  }
	| { resource: "invitations" | "operators"; id: string; action: "revoke" };

export const auditReason = z
	.string()
	.trim()
	.min(1, "Enter a reason for this change.")
	.refine((value) => [...value].length <= 500, "Use at most 500 characters.")
	.refine(
		(value) => !/[\p{Cc}\p{Zl}\p{Zp}]/u.test(value),
		"Use a single line without control characters.",
	);

export type AuditFilters = {
	actor?: string;
	action?: string;
	resource_type?: string;
	from?: string;
	until?: string;
};
export type ListScope =
	| { resource: Exclude<Collection, "projects" | "invitations"> }
	| { resource: "projects" | "invitations"; organization?: string }
	| { resource: "memberships" | "members"; id: string };
