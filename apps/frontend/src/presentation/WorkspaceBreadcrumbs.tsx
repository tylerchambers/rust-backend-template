import {
	BreadcrumbAncestor,
	BreadcrumbTrail,
} from "@repo/ui/components/breadcrumb-trail";
import { Link } from "@tanstack/react-router";
import type { JSX } from "react";

export function WorkspaceBreadcrumbs({
	current,
	organizationId,
	organizationName = "Projects",
	project,
	viaSettings = false,
}: {
	current: string;
	organizationId?: string | undefined;
	organizationName?: string | undefined;
	project?: { id: string; name: string } | undefined;
	viaSettings?: boolean;
}): JSX.Element {
	return (
		<BreadcrumbTrail current={current}>
			<BreadcrumbAncestor>
				<Link to="/" activeOptions={{ exact: true }}>
					Organizations
				</Link>
			</BreadcrumbAncestor>
			{organizationId && (
				<BreadcrumbAncestor>
					<Link
						to="/organizations/$organizationId"
						params={{ organizationId }}
						activeOptions={{ exact: true }}
					>
						{organizationName}
					</Link>
				</BreadcrumbAncestor>
			)}
			{organizationId && viaSettings && (
				<BreadcrumbAncestor>
					<Link
						to="/organizations/$organizationId/settings"
						params={{ organizationId }}
					>
						Settings
					</Link>
				</BreadcrumbAncestor>
			)}
			{organizationId && project && (
				<BreadcrumbAncestor>
					<Link
						to="/organizations/$organizationId/projects/$projectId"
						params={{ organizationId, projectId: project.id }}
						activeOptions={{ exact: true }}
					>
						{project.name}
					</Link>
				</BreadcrumbAncestor>
			)}
		</BreadcrumbTrail>
	);
}
