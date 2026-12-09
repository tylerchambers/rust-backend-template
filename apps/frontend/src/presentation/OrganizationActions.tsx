import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { Navigate } from "@tanstack/react-router";
import { Info } from "lucide-react";
import { type JSX, useId, useState } from "react";
import { useBackend } from "../application/backend";
import {
	applyOrganizationChange,
	type OrganizationAction,
} from "../application/organizationLifecycle";
import { Button } from "../components/ui/button";
import {
	Card,
	CardContent,
	CardHeader,
	CardTitle,
} from "../components/ui/card";
import { Input } from "../components/ui/input";
import {
	Tooltip,
	TooltipContent,
	TooltipProvider,
	TooltipTrigger,
} from "../components/ui/tooltip";
import { canLeaveOrganization } from "../domain/team";
import { workspaceName } from "../domain/workspace";
import { memberList } from "../infrastructure/members";
import type { Organization } from "../infrastructure/organizations";
import { ConfirmAction } from "./ConfirmAction";
import { FormField } from "./shared/FormField";

export function OrganizationActions({
	org,
}: {
	org: Organization;
}): JSX.Element {
	const client = useBackend();
	const cache = useQueryClient();
	const members = useInfiniteQuery(memberList(client, org.id, org.isAdmin));
	const id = useId();
	const [name, setName] = useState<string | null>(null);
	const [draft, setDraft] = useState<OrganizationAction | null>(null);
	const [departed, setDeparted] = useState(false);
	const parsed = workspaceName.safeParse(name ?? org.name);
	const error = parsed.success ? undefined : parsed.error.issues[0]?.message;
	const canLeave = canLeaveOrganization(
		org.isAdmin,
		members.data?.pages.flat() ?? [],
	);
	const onlyAdmin =
		org.isAdmin && members.isSuccess && !members.hasNextPage && !canLeave;
	const leaveCheckIncomplete =
		org.isAdmin &&
		!canLeave &&
		!members.isError &&
		(!members.isSuccess || members.hasNextPage);
	const leaveExplanation = onlyAdmin
		? "You’re the only active administrator. Invite or promote another member to admin before leaving."
		: leaveCheckIncomplete && members.hasNextPage
			? "Load more members to check for another administrator before leaving."
			: leaveCheckIncomplete
				? "Checking whether you can leave this organization…"
				: undefined;
	if (departed) return <Navigate to="/" replace />;

	return (
		<Card className="max-w-lg">
			<CardHeader>
				<CardTitle>Organization and membership</CardTitle>
			</CardHeader>
			<CardContent className="space-y-5">
				{org.isAdmin && (
					<form
						className="space-y-3"
						onSubmit={(event) => {
							event.preventDefault();
							if (parsed.success && parsed.data !== org.name)
								setDraft({ kind: "rename", name: parsed.data });
						}}
					>
						<FormField id={id} label="Organization name" required error={error}>
							<Input
								id={id}
								value={name ?? org.name}
								required
								aria-invalid={Boolean(error) || undefined}
								aria-describedby={error ? `${id}-error` : undefined}
								onChange={(event) => setName(event.currentTarget.value)}
							/>
						</FormField>
						<Button
							type="submit"
							variant="outline"
							disabled={!parsed.success || parsed.data === org.name}
						>
							Rename organization
						</Button>
					</form>
				)}
				<div className="flex flex-wrap items-center gap-2">
					<Button
						variant="outline"
						disabled={onlyAdmin || leaveCheckIncomplete}
						onClick={() => setDraft({ kind: "leave" })}
					>
						Leave organization
					</Button>
					{leaveExplanation && (
						<TooltipProvider delayDuration={200}>
							<Tooltip>
								<TooltipTrigger asChild>
									<Button
										variant="ghost"
										size="icon-sm"
										className="-ml-1 text-muted-foreground"
										aria-label="Why can't I leave this organization?"
									>
										<Info aria-hidden="true" />
									</Button>
								</TooltipTrigger>
								<TooltipContent>{leaveExplanation}</TooltipContent>
							</Tooltip>
						</TooltipProvider>
					)}
					{org.isAdmin && (
						<Button
							variant="destructive"
							onClick={() => setDraft({ kind: "delete" })}
						>
							Delete organization
						</Button>
					)}
				</div>
				{draft && (
					<ConfirmAction
						destructive={draft.kind !== "rename"}
						label={
							{
								rename: "Rename organization",
								leave: "Leave organization",
								delete: "Delete organization",
							}[draft.kind]
						}
						description={
							draft.kind === "rename"
								? `Rename ${org.name} to ${draft.name}?`
								: draft.kind === "delete"
									? `Permanently delete ${org.name}, its projects, invitations and memberships? This cannot be undone.`
									: `Leave ${org.name} and lose access to its projects?`
						}
						submit={() => applyOrganizationChange(client, cache, org.id, draft)}
						onCancel={() => setDraft(null)}
						onSuccess={() => {
							if (draft.kind !== "rename") setDeparted(true);
							setName(null);
							setDraft(null);
						}}
					/>
				)}
			</CardContent>
		</Card>
	);
}
