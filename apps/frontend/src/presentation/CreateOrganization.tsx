import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { type JSX, useId, useState } from "react";
import { useBackend } from "../application/backend";
import { Button } from "../components/ui/button";
import {
	Card,
	CardContent,
	CardDescription,
	CardHeader,
	CardTitle,
} from "../components/ui/card";
import { Input } from "../components/ui/input";
import { workspaceName } from "../domain/workspace";
import {
	createOrganization,
	organizationListKey,
} from "../infrastructure/organizations";
import { workspaceError } from "../infrastructure/workspaceResponse";
import { QueryErrorAlert, Spinner } from "./shared/Feedback";
import { FormField } from "./shared/FormField";

export function CreateOrganization(): JSX.Element {
	const client = useBackend();
	const cache = useQueryClient();
	const navigate = useNavigate();
	const nameId = useId();
	const [name, setName] = useState("");
	const parsed = workspaceName.safeParse(name);
	const nameError =
		name && !parsed.success ? parsed.error.issues[0]?.message : undefined;
	const create = useMutation({
		mutationFn: (newName: string) => createOrganization(client, newName),
		networkMode: "always",
		retry: false,
		onSuccess: () => cache.invalidateQueries({ queryKey: organizationListKey }),
	});

	return (
		<Card className="max-w-lg">
			<CardHeader>
				<CardTitle>
					<h1 className="text-xl font-semibold tracking-tight">
						New organization
					</h1>
				</CardTitle>
				<CardDescription>
					Create a workspace to organize projects and manage team access.
				</CardDescription>
			</CardHeader>
			<CardContent>
				<form
					className="space-y-4"
					onSubmit={(event) => {
						event.preventDefault();
						if (parsed.success && !create.isPending) {
							create.mutate(parsed.data, {
								onSuccess: () => void navigate({ to: "/", replace: true }),
							});
						}
					}}
				>
					<FormField
						id={nameId}
						label="Organization name"
						required
						error={nameError}
					>
						<Input
							id={nameId}
							type="text"
							required
							value={name}
							disabled={create.isPending}
							aria-invalid={Boolean(nameError) || undefined}
							aria-describedby={nameError ? `${nameId}-error` : undefined}
							onChange={(event) => {
								setName(event.currentTarget.value);
								create.reset();
							}}
						/>
					</FormField>
					{create.isError && (
						<QueryErrorAlert
							title="Organization not created"
							message={workspaceError(create.error)}
						/>
					)}
					<div className="flex flex-wrap items-center gap-2 pt-1">
						<Button
							type="submit"
							disabled={!parsed.success || create.isPending}
						>
							{create.isPending && <Spinner />}
							Create organization
						</Button>
						{!create.isPending && (
							<Button asChild variant="outline">
								<Link to="/">Cancel</Link>
							</Button>
						)}
					</div>
				</form>
			</CardContent>
		</Card>
	);
}
