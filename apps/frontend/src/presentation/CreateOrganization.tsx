import { QueryErrorAlert, Spinner } from "@repo/ui/components/feedback";
import { FormField } from "@repo/ui/components/form-field";
import { FormActions, StackedForm } from "@repo/ui/components/form-layout";
import { PageHeader } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { Input } from "@repo/ui/components/ui/input";
import { Link, useNavigate } from "@tanstack/react-router";
import { type JSX, useId, useState } from "react";
import { useOrganizationCreation } from "../application/organizationLifecycle";
import { workspaceName } from "../domain/workspace";
import {
	isForbidden,
	workspaceError,
} from "../infrastructure/workspaceResponse";
import { OrdinarySignIn } from "./OrdinarySignIn";

export function CreateOrganization(): JSX.Element {
	const navigate = useNavigate();
	const nameId = useId();
	const [name, setName] = useState("");
	const parsed = workspaceName.safeParse(name);
	const nameError =
		name && !parsed.success ? parsed.error.issues[0]?.message : undefined;
	const create = useOrganizationCreation();

	return (
		<StackedForm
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
			{isForbidden(create.error) && <OrdinarySignIn />}
			<FormActions>
				<Button type="submit" disabled={!parsed.success || create.isPending}>
					{create.isPending && <Spinner />}
					Create organization
				</Button>
				{!create.isPending && (
					<Button asChild variant="outline">
						<Link to="/">Cancel</Link>
					</Button>
				)}
			</FormActions>
		</StackedForm>
	);
}
