import { Link } from "@tanstack/react-router";
import { Layers } from "lucide-react";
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
	viaSettings = false,
}: {
	current: string;
	organizationId?: string | undefined;
	organizationName?: string | undefined;
	viaSettings?: boolean;
}): JSX.Element {
	return (
		<Breadcrumb>
			<BreadcrumbList>
				<BreadcrumbItem>
					<BreadcrumbLink asChild>
						<Link to="/" activeOptions={{ exact: true }}>
							<Layers
								className="size-3.5 shrink-0 text-primary"
								aria-hidden="true"
							/>
							<span>Organizations</span>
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
				<BreadcrumbSeparator />
				<BreadcrumbItem>
					<BreadcrumbPage>{current}</BreadcrumbPage>
				</BreadcrumbItem>
			</BreadcrumbList>
		</Breadcrumb>
	);
}
