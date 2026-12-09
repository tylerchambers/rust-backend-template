import { Layers } from "lucide-react";
import type { JSX, ReactNode } from "react";
import { buttonVariants } from "../components/ui/button";
import { cn } from "../lib/utils";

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
		<div className="min-h-screen bg-background text-foreground">
			<button
				type="button"
				className={cn(
					buttonVariants({ variant: "outline", size: "sm" }),
					"skip-link sr-only bg-background shadow-md focus:not-sr-only focus:fixed focus:top-3 focus:left-3 focus:z-60",
				)}
				onClick={() => document.getElementById("workspace")?.focus()}
			>
				Skip to content
			</button>
			<header className="sticky top-0 z-40 border-b bg-card/95 backdrop-blur-xs">
				<div className="mx-auto flex h-14 max-w-4xl items-center justify-between gap-3 px-4 sm:px-6">
					<a
						href={homeHref}
						className="inline-flex shrink-0 items-center gap-2 rounded-sm text-sm font-semibold tracking-tight text-foreground transition-opacity hover:opacity-80"
					>
						<span className="flex size-7 items-center justify-center rounded-md border border-primary-border bg-primary-subtle text-primary">
							<Layers className="size-4" aria-hidden="true" />
						</span>
						<span>Project desk</span>
					</a>
					{profile && (
						<div className="flex min-w-0 items-center gap-1">{profile}</div>
					)}
				</div>
			</header>
			<main
				id="workspace"
				tabIndex={-1}
				className="mx-auto max-w-4xl px-4 py-6 outline-none sm:px-6 sm:py-8"
			>
				{children}
			</main>
		</div>
	);
}
