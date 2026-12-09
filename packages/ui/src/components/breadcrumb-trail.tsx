import type { JSX, ReactElement, ReactNode } from "react";
import {
	Breadcrumb,
	BreadcrumbItem,
	BreadcrumbLink,
	BreadcrumbList,
	BreadcrumbPage,
	BreadcrumbSeparator,
} from "./ui/breadcrumb";

export function BreadcrumbTrail({
	current,
	children,
}: {
	current: string;
	children: ReactNode;
}): JSX.Element {
	return (
		<Breadcrumb>
			<BreadcrumbList>
				{children}
				<BreadcrumbItem>
					<BreadcrumbPage>{current}</BreadcrumbPage>
				</BreadcrumbItem>
			</BreadcrumbList>
		</Breadcrumb>
	);
}

export function BreadcrumbAncestor({
	children,
}: {
	children: ReactElement;
}): JSX.Element {
	return (
		<>
			<BreadcrumbItem>
				<BreadcrumbLink asChild>{children}</BreadcrumbLink>
			</BreadcrumbItem>
			<BreadcrumbSeparator />
		</>
	);
}
