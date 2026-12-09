import { Link } from "@tanstack/react-router";
import type { JSX, ReactNode } from "react";
import type { Collection, Resource } from "./models";

export const titles: Record<Collection, string> = {
	accounts: "Accounts",
	organizations: "Organizations",
	projects: "Projects",
	invitations: "Invitations",
	operators: "Operators",
	"audit-log": "Audit log",
};

export function RecordLink({
	resource,
	id,
	children,
}: {
	resource: Resource;
	id: string;
	children: ReactNode;
}): JSX.Element {
	return (
		<Link className="text-link" to="/$resource/$id" params={{ resource, id }}>
			{children}
		</Link>
	);
}
