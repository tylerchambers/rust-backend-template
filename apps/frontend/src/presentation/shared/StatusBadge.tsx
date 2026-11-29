import type { JSX } from "react";
import { Badge } from "../../components/ui/badge";
import { roleLabel } from "../../domain/workspace";

export function RoleBadge({ isAdmin }: { isAdmin: boolean }): JSX.Element {
	return (
		<Badge variant={isAdmin ? "primary" : "outline"}>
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
	status: "pending" | "accepted" | "revoked" | "expired";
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
