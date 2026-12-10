import type { DataColumn } from "@repo/ui/components/data-table";
import { Timestamp } from "@repo/ui/components/timestamp";
import { Badge } from "@repo/ui/components/ui/badge";
import type { ReactNode } from "react";
import type { z } from "zod";
import type { auditEvent, membership, Resource } from "./models";
import { RecordLink } from "./navigation";
import {
	accountMembershipsSpec,
	accountSpec,
	auditSpec,
	type CollectionSpec,
	type EntitySpec,
	invitationSpec,
	operatorSpec,
	organizationMembersSpec,
	organizationSpec,
	projectSpec,
} from "./resources";

export type Field<T> = { label: string; show: (row: T) => ReactNode };
export type TableSpec<T extends Record<string, unknown>> = CollectionSpec<T> & {
	columns: DataColumn<T>[];
};
export type Entity<T extends { id: string }> = EntitySpec<T> &
	TableSpec<T> & {
		fields: Field<T>[];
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

function presentEntity<T extends { id: string }>(
	spec: EntitySpec<T>,
	primaryLabel: string,
	fields: Field<NoInfer<T>>[],
): Entity<T> {
	return {
		...spec,
		fields,
		columns: columns<T>([
			{
				label: primaryLabel,
				show: (row) => (
					<RecordLink resource={spec.resource} id={row.id}>
						{spec.name(row)}
					</RecordLink>
				),
			},
			...fields,
		]),
	};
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

export const accounts = presentEntity(accountSpec, "Email", [
	{
		label: "Status",
		show: (row) => state(!row.disabled, "Active", "Suspended"),
	},
	{ label: "Verified", show: (row) => <Timestamp value={row.verified_at} /> },
]);

export const organizations = presentEntity(organizationSpec, "Name", [
	{
		label: "Status",
		show: (row) => state(!row.archived, "Active", "Archived"),
	},
]);

export const projects = presentEntity(projectSpec, "Name", [
	{ label: "Organization", show: owner },
	{
		label: "Status",
		show: (row) => state(!row.archived, "Active", "Archived"),
	},
	{ label: "Version", show: (row) => row.version },
]);

export const invitations = presentEntity(invitationSpec, "Recipient", [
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
	{ label: "Expires", show: (row) => <Timestamp value={row.expires_at} /> },
]);

export const operators = presentEntity(operatorSpec, "Email", [
	{
		label: "Access",
		show: (row) => state(!row.revoked, "Active", "Revoked"),
	},
	{
		label: "Provisioned",
		show: (row) => <Timestamp value={row.created_at} />,
	},
]);

export const accountMemberships: TableSpec<z.infer<typeof membership>> = {
	...accountMembershipsSpec,
	columns: columns<z.infer<typeof membership>>([
		{ label: "Organization", show: owner },
		{ label: "Role", show: role },
	]),
};

export const organizationMembers: TableSpec<z.infer<typeof membership>> = {
	...organizationMembersSpec,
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
	...auditSpec,
	columns: columns([
		{
			label: "When / Action",
			show: (row) => (
				<div>
					<Timestamp value={row.occurred_at} />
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
