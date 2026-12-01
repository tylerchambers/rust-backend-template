import { useQueryClient } from "@tanstack/react-query";
import { Navigate } from "@tanstack/react-router";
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
import { workspaceName } from "../domain/workspace";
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
	const id = useId();
	const [name, setName] = useState<string | null>(null);
	const [draft, setDraft] = useState<OrganizationAction | null>(null);
	const [departed, setDeparted] = useState(false);
	const parsed = workspaceName.safeParse(name ?? org.name);
	const error = parsed.success ? undefined : parsed.error.issues[0]?.message;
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
				<div className="flex flex-wrap gap-2">
					<Button variant="outline" onClick={() => setDraft({ kind: "leave" })}>
						Leave organization
					</Button>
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
									: `Leave ${org.name} and lose access to its projects? The organization must keep an active administrator.`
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
