import { Link, useNavigate } from "@tanstack/react-router";
import { type JSX, useId, useState } from "react";
import { useOrganizationCreation } from "../application/projectLifecycle";
import { Button } from "../components/ui/button";
import { Input } from "../components/ui/input";
import { workspaceName } from "../domain/workspace";
import { workspaceError } from "../infrastructure/workspaceResponse";
import { QueryErrorAlert, Spinner } from "./shared/Feedback";
import { FormField } from "./shared/FormField";
import { PageHeader } from "./shared/PageHeader";

export function CreateOrganization(): JSX.Element {
	const navigate = useNavigate();
	const nameId = useId();
	const [name, setName] = useState("");
	const parsed = workspaceName.safeParse(name);
	const nameError =
		name && !parsed.success ? parsed.error.issues[0]?.message : undefined;
	const create = useOrganizationCreation();

	return (
		<form
			className="max-w-lg space-y-4"
			onSubmit={(event) => {
				event.preventDefault();
				if (parsed.success && !create.isPending) {
					create.mutate(parsed.data, {
						onSuccess: () => void navigate({ to: "/", replace: true }),
					});
				}
			}}
		>
			<PageHeader
				title="New organization"
				description="Create a workspace to organize projects and manage team access."
			/>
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
			<div className="flex flex-wrap items-center gap-2">
				<Button type="submit" disabled={!parsed.success || create.isPending}>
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
	);
}
