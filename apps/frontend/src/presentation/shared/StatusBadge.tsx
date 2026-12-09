import { Badge } from "@repo/ui/components/ui/badge";
import type { JSX } from "react";
import type { InvitationStatus } from "../../domain/team";
import { roleLabel } from "../../domain/workspace";

export function RoleBadge({ isAdmin }: { isAdmin: boolean }): JSX.Element {
	return (
		<Badge variant={isAdmin ? "secondary" : "outline"}>
			{roleLabel(isAdmin)}
		</Badge>
	);
}

export function ProjectStatusBadge({
	archived,
}: {
	archived: boolean;
}): JSX.Element {
	return (
		<Badge variant={archived ? "secondary" : "success"}>
			{archived ? "Archived" : "Active"}
		</Badge>
	);
}

export function InvitationStatusBadge({
	status,
}: {
	status: InvitationStatus;
}): JSX.Element {
	const variant =
		status === "pending"
			? "warning"
			: status === "accepted"
				? "success"
				: status === "revoked"
					? "destructive"
					: "secondary";
	return (
		<Badge variant={variant} className="capitalize">
			{status}
		</Badge>
	);
}
