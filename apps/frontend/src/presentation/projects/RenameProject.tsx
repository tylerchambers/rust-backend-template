import { AlertTriangle } from "lucide-react";
import { type JSX, useId } from "react";
import { Alert, AlertDescription, AlertTitle } from "../../components/ui/alert";
import { Button } from "../../components/ui/button";
import { Card, CardContent } from "../../components/ui/card";
import { Input } from "../../components/ui/input";
import type { Project } from "../../infrastructure/projects";
import { QueryErrorAlert, Spinner } from "../shared/Feedback";
import { useProjectRename } from "./useProjectRename";

function focusName(input: HTMLInputElement | null): void {
	input?.focus();
}

export function RenameProject({
	project,
	onSaved,
	onCancel,
}: {
	project: Project;
	onSaved: (name: string) => void;
	onCancel: () => void;
}): JSX.Element {
	const edit = useProjectRename(project, onSaved, onCancel);
	const conflict = edit.conflict;
	const inputId = useId();
	const description =
		edit.base.version !== project.version
			? `Editing version ${edit.base.version}: ${edit.base.name}`
			: undefined;

	return (
		<Card className="max-w-lg">
			<CardContent>
				<form
					className="space-y-4"
					aria-label={`Rename ${project.name}`}
					onSubmit={(event) => {
						event.preventDefault();
						edit.save();
					}}
					onKeyDown={(event) => {
						if (event.key === "Escape" && !edit.isSaving) {
							event.preventDefault();
							edit.cancel();
						}
					}}
				>
					<div className="space-y-1.5">
						<Input
							id={inputId}
							aria-label="New project name"
							ref={focusName}
							type="text"
							className="h-10 text-base font-medium"
							required
							value={edit.name}
							disabled={edit.isSaving}
							aria-invalid={Boolean(edit.nameError) || undefined}
							aria-describedby={
								[
									description ? `${inputId}-description` : null,
									edit.nameError ? `${inputId}-error` : null,
								]
									.filter(Boolean)
									.join(" ") || undefined
							}
							onChange={(event) => edit.setName(event.currentTarget.value)}
						/>
						{description && (
							<p
								id={`${inputId}-description`}
								className="text-xs text-muted-foreground"
							>
								{description}
							</p>
						)}
						{edit.nameError && (
							<p
								id={`${inputId}-error`}
								className="text-xs font-medium text-destructive"
							>
								{edit.nameError}
							</p>
						)}
					</div>
					{conflict && (
						<Alert variant="warning">
							<AlertTriangle aria-hidden="true" />
							<AlertTitle>Project changed. Name not saved.</AlertTitle>
							<AlertDescription>
								{conflict.kind === "pending" && (
									<div
										role="status"
										className="flex items-center gap-2 text-sm text-muted-foreground"
									>
										<Spinner />
										<span>
											{conflict.fetching
												? "Loading the latest version…"
												: "Waiting for the latest version…"}
										</span>
									</div>
								)}
								{conflict.kind === "failed" && (
									<>
										<p>{conflict.message}</p>
										<Button
											variant="outline"
											size="sm"
											className="mt-1 bg-background"
											onClick={conflict.retry}
										>
											Retry loading version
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
											Current name (version {conflict.version}):{" "}
											<strong className="font-medium text-foreground">
												{conflict.name}
											</strong>
										</p>
										<Button
											variant="outline"
											size="sm"
											className="mt-1 bg-background"
											onClick={conflict.accept}
										>
											Continue with this version
										</Button>
									</>
								)}
							</AlertDescription>
						</Alert>
					)}
					{edit.saveError !== null && (
						<QueryErrorAlert title="Name not saved" message={edit.saveError} />
					)}
					<div className="flex flex-wrap items-center gap-2">
						<Button type="submit" disabled={!edit.canSave || edit.isSaving}>
							{edit.isSaving && <Spinner />}
							Save name
						</Button>
						<Button
							type="button"
							variant="outline"
							disabled={edit.isSaving}
							onClick={edit.cancel}
						>
							Cancel
						</Button>
					</div>
				</form>
			</CardContent>
		</Card>
	);
}
