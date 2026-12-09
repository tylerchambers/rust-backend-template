import type { DataColumn } from "@repo/ui/components/data-table";
import { Badge } from "@repo/ui/components/ui/badge";
import type { ReactNode } from "react";
import type { z } from "zod";
import {
	account,
	auditEvent,
	invitation,
	membership,
	operator,
	organization,
	project,
	type Resource,
	type Transition,
} from "./models";
import { RecordLink } from "./navigation";

export type Field<T> = { label: string; show: (row: T) => ReactNode };
export type TableSpec<T extends Record<string, unknown>> = {
	schema: z.ZodType<T>;
	key: (row: T) => string;
	columns: DataColumn<T>[];
};
type LifecycleAction = Transition | string | null;
export type Entity<T extends { id: string }> = TableSpec<T> & {
	resource: Resource;
	noun: string;
	name: (row: T) => string;
	fields: Field<T>[];
	change: (row: T) => LifecycleAction;
};

function columns<T extends Record<string, unknown>>(
	fields: Field<T>[],
): DataColumn<T>[] {
	return fields.map(({ label, show }, index) => ({
		id: label,
		header: label,
		cell: ({ row }) => show(row.original),
		meta: index === 0 ? { kind: "primary" } : { mobileLabel: label },
	}));
}
function entity<T extends { id: string }>(
	resource: Resource,
	noun: string,
	primaryLabel: string,
	schema: z.ZodType<T>,
	name: (row: NoInfer<T>) => string,
	fields: Field<NoInfer<T>>[],
	change: (row: NoInfer<T>) => LifecycleAction,
): Entity<T> {
	return {
		resource,
		noun,
		schema,
		name,
		fields,
		change,
		key: (row) => row.id,
		columns: columns<T>([
			{
				label: primaryLabel,
				show: (row) => (
					<RecordLink resource={resource} id={row.id}>
						{name(row)}
					</RecordLink>
				),
			},
			...fields,
		]),
	};
}
const dateFormat = new Intl.DateTimeFormat(undefined, {
	dateStyle: "medium",
	timeStyle: "medium",
});
function time(value: string): ReactNode {
	return (
		<time dateTime={value} title={value}>
			{dateFormat.format(new Date(value))}
		</time>
	);
}
function state(active: boolean, yes: string, no: string): ReactNode {
	return (
		<Badge variant={active ? "success" : "secondary"}>
			{active ? yes : no}
		</Badge>
	);
}
function owner(row: {
	organization_id: string;
	organization_name: string;
}): ReactNode {
	return (
		<RecordLink resource="organizations" id={row.organization_id}>
			{row.organization_name}
		</RecordLink>
	);
}
function role(row: { is_admin: boolean }): string {
	return row.is_admin ? "Administrator" : "Member";
}

export const accounts = entity(
	"accounts",
	"Account",
	"Email",
	account,
	(row) => row.email,
	[
		{
			label: "Status",
			show: (row) => state(!row.disabled, "Active", "Suspended"),
		},
		{ label: "Verified", show: (row) => time(row.verified_at) },
	],
	(row) => ({
		resource: "accounts",
		id: row.id,
		action: row.disabled ? "restore" : "suspend",
	}),
);
export const organizations = entity(
	"organizations",
	"Organization",
	"Name",
	organization,
	(row) => row.name,
	[
		{
			label: "Status",
			show: (row) => state(!row.archived, "Active", "Archived"),
		},
	],
	(row) => ({
		resource: "organizations",
		id: row.id,
		action: row.archived ? "restore" : "archive",
	}),
);
export const projects = entity(
	"projects",
	"Project",
	"Name",
	project,
	(row) => row.name,
	[
		{ label: "Organization", show: owner },
		{
			label: "Status",
			show: (row) => state(!row.archived, "Active", "Archived"),
		},
		{ label: "Version", show: (row) => row.version },
	],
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
export const invitations = entity(
	"invitations",
	"Invitation",
	"Recipient",
	invitation,
	(row) => row.email,
	[
		{ label: "Organization", show: owner },
		{ label: "Role", show: role },
		{
			label: "Status",
			show: (row) => (
				<Badge variant="outline" className="capitalize">
					{row.status}
				</Badge>
			),
		},
		{ label: "Expires", show: (row) => time(row.expires_at) },
	],
	(row) => {
		if (row.status !== "pending") return null;
		return row.organization_archived
			? "Restore the organization before revoking this invitation."
			: { resource: "invitations", id: row.id, action: "revoke" };
	},
);
export const operators = entity(
	"operators",
	"Operator",
	"Email",
	operator,
	(row) => row.email,
	[
		{
			label: "Access",
			show: (row) => state(!row.revoked, "Active", "Revoked"),
		},
		{ label: "Provisioned", show: (row) => time(row.created_at) },
	],
	(row) =>
		row.revoked
			? null
			: { resource: "operators", id: row.id, action: "revoke" },
);

export const accountMemberships: TableSpec<z.infer<typeof membership>> = {
	schema: membership,
	key: (row) => row.organization_id,
	columns: columns<z.infer<typeof membership>>([
		{ label: "Organization", show: owner },
		{ label: "Role", show: role },
	]),
};
export const organizationMembers: TableSpec<z.infer<typeof membership>> = {
	schema: membership,
	key: (row) => row.account_id,
	columns: columns<z.infer<typeof membership>>([
		{
			label: "Account",
			show: (row) => (
				<RecordLink resource="accounts" id={row.account_id}>
					{row.email}
				</RecordLink>
			),
		},
		{ label: "Role", show: role },
		{
			label: "Status",
			show: (row) => state(!row.disabled, "Active", "Suspended"),
		},
	]),
};

const targetCollections: Readonly<Record<string, Resource>> = {
	account: "accounts",
	organization: "organizations",
	project: "projects",
	invitation: "invitations",
	operator: "operators",
};
export const audit: TableSpec<z.infer<typeof auditEvent>> = {
	schema: auditEvent,
	key: (row) => row.id,
	columns: columns([
		{
			label: "When / Action",
			show: (row) => (
				<div>
					{time(row.occurred_at)}
					<div className="text-xs font-normal text-secondary-foreground">
						{row.action}
					</div>
				</div>
			),
		},
		{
			label: "Actor",
			show: (row) => (
				<RecordLink resource="operators" id={row.operator_id}>
					{row.operator_id}
				</RecordLink>
			),
		},
		{
			label: "Target",
			show: (row) => {
				const resource = Object.hasOwn(targetCollections, row.resource_type)
					? targetCollections[row.resource_type]
					: undefined;
				return (
					<div>
						<span className="block text-xs text-secondary-foreground">
							{row.resource_type}
						</span>
						{resource ? (
							<RecordLink resource={resource} id={row.target_id}>
								{row.target_id}
							</RecordLink>
						) : (
							row.target_id
						)}
						{row.reviewed_version !== null && (
							<span className="block text-xs text-secondary-foreground">
								Reviewed version: {row.reviewed_version}
							</span>
						)}
					</div>
				);
			},
		},
		{
			label: "Organization",
			show: (row) =>
				row.organization_id ? (
					<RecordLink resource="organizations" id={row.organization_id}>
						{row.organization_id}
					</RecordLink>
				) : (
					"—"
				),
		},
		{ label: "Reason", show: (row) => row.reason },
		{ label: "Correlation ID", show: (row) => row.correlation_id },
	]),
};
