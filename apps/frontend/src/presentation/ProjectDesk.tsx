import { buttonVariants } from "@repo/ui/components/ui/button";
import { cn } from "@repo/ui/lib/utils";
import type { JSX, ReactNode } from "react";

export function ProjectDesk({
	homeHref = "/",
	profile,
	children,
}: {
	homeHref?: string;
	profile?: ReactNode;
	children: ReactNode;
}): JSX.Element {
	return (
		<div className="min-h-screen">
			<button
				type="button"
				className={cn(
					buttonVariants({ variant: "outline", size: "sm" }),
					"sr-only focus:not-sr-only focus:fixed focus:top-3 focus:left-3 focus:z-60",
				)}
				onClick={() => document.getElementById("workspace")?.focus()}
			>
				Skip to content
			</button>
			<header className="sticky top-0 z-40 border-b bg-card">
				<div className="mx-auto flex h-12 max-w-4xl items-center justify-between gap-3 px-4 sm:px-6">
					<a
						href={homeHref}
						className="inline-flex min-h-control shrink-0 items-center font-semibold hover:underline"
					>
						Project desk
					</a>
					{profile && (
						<div className="flex min-w-0 items-center gap-1">{profile}</div>
					)}
				</div>
			</header>
			<main
				id="workspace"
				tabIndex={-1}
				className="mx-auto max-w-4xl px-4 py-6 sm:px-6"
			>
				{children}
			</main>
		</div>
	);
}
