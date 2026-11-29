import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { type JSX, useId, useState } from "react";
import { useBackend } from "../../application/backend";
import { Button } from "../../components/ui/button";
import {
	Card,
	CardContent,
	CardDescription,
	CardHeader,
	CardTitle,
} from "../../components/ui/card";
import { Input } from "../../components/ui/input";
import { workspaceName } from "../../domain/workspace";
import { createProject, projectList } from "../../infrastructure/projects";
import { workspaceError } from "../../infrastructure/workspaceResponse";
import { QueryErrorAlert, Spinner } from "../shared/Feedback";
import { FormField } from "../shared/FormField";

export function CreateProject({
	organizationId,
}: {
	organizationId: string;
}): JSX.Element {
	const client = useBackend();
	const cache = useQueryClient();
	const navigate = useNavigate();
	const nameId = useId();
	const projectsPage = {
		to: "/organizations/$organizationId",
		params: { organizationId },
	} as const;
	const [name, setName] = useState("");
	const parsed = workspaceName.safeParse(name);
	const nameError =
		name && !parsed.success ? parsed.error.issues[0]?.message : undefined;
	const create = useMutation({
		mutationFn: (newName: string) =>
			createProject(client, organizationId, newName),
		networkMode: "always",
		retry: false,
		onSuccess: () =>
			cache.invalidateQueries({
				queryKey: projectList(client, organizationId).queryKey,
			}),
	});

	return (
		<Card className="max-w-lg">
			<CardHeader>
				<CardTitle>
					<h1 className="text-xl font-semibold tracking-tight">New project</h1>
				</CardTitle>
				<CardDescription>
					Add a project to this organization workspace.
				</CardDescription>
			</CardHeader>
			<CardContent>
				<form
					className="space-y-4"
					aria-label="Create project"
					onSubmit={(event) => {
						event.preventDefault();
						if (parsed.success && !create.isPending) {
							create.mutate(parsed.data, {
								onSuccess: () =>
									void navigate({ ...projectsPage, replace: true }),
							});
						}
					}}
				>
					<FormField
						id={nameId}
						label="Project name"
						required
						error={nameError}
					>
						<Input
							id={nameId}
							type="text"
							required
							disabled={create.isPending}
							value={name}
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
							title="Project not created"
							message={workspaceError(create.error)}
						/>
					)}
					<div className="flex flex-wrap items-center gap-2 pt-1">
						<Button
							type="submit"
							disabled={!parsed.success || create.isPending}
						>
							{create.isPending && <Spinner />}
							Create project
						</Button>
						{!create.isPending && (
							<Button asChild variant="outline">
								<Link {...projectsPage}>Cancel</Link>
							</Button>
						)}
					</div>
				</form>
			</CardContent>
		</Card>
	);
}
