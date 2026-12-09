import { QueryErrorAlert, Spinner } from "@repo/ui/components/feedback";
import { FormField } from "@repo/ui/components/form-field";
import { FormActions, StackedForm } from "@repo/ui/components/form-layout";
import { PageHeader } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { Input } from "@repo/ui/components/ui/input";
import { Link, useNavigate } from "@tanstack/react-router";
import { type JSX, useId, useState } from "react";
import { useProjectCreation } from "../../application/projectLifecycle";
import { workspaceName } from "../../domain/workspace";
import { workspaceError } from "../../infrastructure/workspaceResponse";

export function CreateProject({
	organizationId,
}: {
	organizationId: string;
}): JSX.Element {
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
	const create = useProjectCreation(organizationId);

	return (
		<StackedForm
			aria-label="Create project"
			onSubmit={(event) => {
				event.preventDefault();
				if (parsed.success && !create.isPending) {
					create.mutate(parsed.data, {
						onSuccess: () => void navigate({ ...projectsPage, replace: true }),
					});
				}
			}}
		>
			<PageHeader
				title="New project"
				description="Add a project to this organization workspace."
			/>
			<FormField id={nameId} label="Project name" required error={nameError}>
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
			<FormActions>
				<Button type="submit" disabled={!parsed.success || create.isPending}>
					{create.isPending && <Spinner />}
					Create project
				</Button>
				{!create.isPending && (
					<Button asChild variant="outline">
						<Link {...projectsPage}>Cancel</Link>
					</Button>
				)}
			</FormActions>
		</StackedForm>
	);
}
