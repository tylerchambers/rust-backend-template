import { Link } from "@tanstack/react-router";
import type { JSX } from "react";
import {
	Breadcrumb,
	BreadcrumbItem,
	BreadcrumbLink,
	BreadcrumbList,
	BreadcrumbPage,
	BreadcrumbSeparator,
} from "../components/ui/breadcrumb";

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
		<Breadcrumb>
			<BreadcrumbList>
				<BreadcrumbItem>
					<BreadcrumbLink asChild>
						<Link to="/" activeOptions={{ exact: true }}>
							Organizations
						</Link>
					</BreadcrumbLink>
				</BreadcrumbItem>
				{organizationId && (
					<>
						<BreadcrumbSeparator />
						<BreadcrumbItem>
							<BreadcrumbLink asChild>
								<Link
									to="/organizations/$organizationId"
									params={{ organizationId }}
									activeOptions={{ exact: true }}
								>
									{organizationName}
								</Link>
							</BreadcrumbLink>
						</BreadcrumbItem>
					</>
				)}
				{organizationId && viaSettings && (
					<>
						<BreadcrumbSeparator />
						<BreadcrumbItem>
							<BreadcrumbLink asChild>
								<Link
									to="/organizations/$organizationId/settings"
									params={{ organizationId }}
								>
									Settings
								</Link>
							</BreadcrumbLink>
						</BreadcrumbItem>
					</>
				)}
				{organizationId && project && (
					<>
						<BreadcrumbSeparator />
						<BreadcrumbItem>
							<BreadcrumbLink asChild>
								<Link
									to="/organizations/$organizationId/projects/$projectId"
									params={{ organizationId, projectId: project.id }}
									activeOptions={{ exact: true }}
								>
									{project.name}
								</Link>
							</BreadcrumbLink>
						</BreadcrumbItem>
					</>
				)}
				<BreadcrumbSeparator />
				<BreadcrumbItem>
					<BreadcrumbPage>{current}</BreadcrumbPage>
				</BreadcrumbItem>
			</BreadcrumbList>
		</Breadcrumb>
	);
}
