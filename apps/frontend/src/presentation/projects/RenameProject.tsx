import { QueryErrorAlert, Spinner } from "@repo/ui/components/feedback";
import { FormField } from "@repo/ui/components/form-field";
import { FormActions, StackedForm } from "@repo/ui/components/form-layout";
import {
	Alert,
	AlertDescription,
	AlertTitle,
} from "@repo/ui/components/ui/alert";
import { Button } from "@repo/ui/components/ui/button";
import { Input } from "@repo/ui/components/ui/input";
import { AlertTriangle } from "lucide-react";
import { type JSX, useId, useRef } from "react";
import { useProjectRename } from "../../application/projectRename";
import type { Project } from "../../infrastructure/projects";

export function RenameProject({ project }: { project: Project }): JSX.Element {
	const input = useRef<HTMLInputElement>(null);
	const edit = useProjectRename(project, () => input.current?.focus());
	const conflict = edit.conflict;
	const inputId = useId();
	const readOnly = project.archived && !edit.hasDraft;

	return (
		<StackedForm
			compact
			onSubmit={(event) => {
				event.preventDefault();
				edit.save();
			}}
			onKeyDown={(event) => {
				if (event.key === "Escape" && edit.hasDraft && !edit.isSaving) {
					event.preventDefault();
					edit.cancel();
				}
			}}
		>
			<FormField
				id={inputId}
				label="Project name"
				error={edit.nameError}
				required={!readOnly}
			>
				<Input
					id={inputId}
					ref={input}
					type="text"
					required={!readOnly}
					value={edit.name}
					readOnly={readOnly || edit.isSaving}
					aria-invalid={Boolean(edit.nameError) || undefined}
					aria-describedby={edit.nameError ? `${inputId}-error` : undefined}
					onChange={(event) => edit.setName(event.currentTarget.value)}
				/>
			</FormField>
			{conflict && (
				<Alert variant="warning">
					<AlertTriangle aria-hidden="true" />
					<AlertTitle>Project changed. Name not saved.</AlertTitle>
					<AlertDescription>
						{conflict.kind === "pending" && (
							<div role="status" className="flex items-center gap-2">
								<Spinner />
								<span>
									{conflict.fetching
										? "Loading the current project…"
										: "Waiting to load the current project…"}
								</span>
							</div>
						)}
						{conflict.kind === "failed" && (
							<>
								<p>{conflict.message}</p>
								<Button
									type="button"
									variant="outline"
									size="sm"
									onClick={conflict.retry}
								>
									Retry loading project
								</Button>
							</>
						)}
						{conflict.kind === "archived" && (
							<p>
								This project was archived. Cancel this edit and restore the
								project before renaming it.
							</p>
						)}
						{conflict.kind === "ready" && (
							<>
								<p>
									Current name: <strong>{conflict.name}</strong>
								</p>
								<Button
									type="button"
									variant="outline"
									size="sm"
									onClick={conflict.accept}
								>
									Keep my draft
								</Button>
							</>
						)}
					</AlertDescription>
				</Alert>
			)}
			{edit.saveError !== null && (
				<QueryErrorAlert title="Name not saved" message={edit.saveError} />
			)}
			{!readOnly && (
				<FormActions>
					<Button type="submit" disabled={!edit.canSave || edit.isSaving}>
						{edit.isSaving && <Spinner />}
						Save changes
					</Button>
					{edit.hasDraft && (
						<Button
							type="button"
							variant="outline"
							disabled={edit.isSaving}
							onClick={edit.cancel}
						>
							Cancel
						</Button>
					)}
				</FormActions>
			)}
		</StackedForm>
	);
}
