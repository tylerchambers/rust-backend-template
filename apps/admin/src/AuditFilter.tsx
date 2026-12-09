import { FormField } from "@repo/ui/components/form-field";
import { Button } from "@repo/ui/components/ui/button";
import { Input } from "@repo/ui/components/ui/input";
import { type JSX, useState } from "react";
import { z } from "zod";
import type { AuditFilters } from "./models";

const fields = [
	["actor", "Actor ID", "text"],
	["action", "Action", "text"],
	["resource_type", "Resource type", "text"],
	["from", "From (local time)", "datetime-local"],
	["until", "Until (local time)", "datetime-local"],
] as const;

export function buildAuditFilter(
	data: FormData,
): { filters: AuditFilters } | { error: string } {
	const filters: AuditFilters = {};
	for (const [name, label] of fields) {
		const raw = data.get(name);
		if (typeof raw !== "string" || !raw.trim()) continue;
		const value = raw.trim();
		if (name === "from" || name === "until") {
			const date = new Date(value);
			if (!Number.isFinite(date.getTime()))
				return { error: `Enter a valid ${label.toLowerCase()}.` };
			filters[name] = date.toISOString();
		} else if (name === "actor" && !z.uuid().safeParse(value).success) {
			return { error: "Enter a valid operator UUID for Actor ID." };
		} else filters[name] = value;
	}
	if (filters.from && filters.until && filters.from >= filters.until)
		return { error: "Until must be later than From." };
	return { filters };
}

export function AuditFilter({
	apply,
}: {
	apply: (value: AuditFilters) => void;
}): JSX.Element {
	const [error, setError] = useState("");
	return (
		<form
			className="rounded-md border bg-card px-3 py-3"
			aria-label="Audit filters"
			onSubmit={(event) => {
				event.preventDefault();
				const result = buildAuditFilter(new FormData(event.currentTarget));
				if ("error" in result) {
					setError(result.error);
					return;
				}
				setError("");
				apply(result.filters);
			}}
			onReset={() => {
				setError("");
				apply({});
			}}
		>
			<div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-5">
				{fields.map(([name, label, type]) => (
					<FormField key={name} id={`audit-${name}`} label={label}>
						<Input id={`audit-${name}`} name={name} type={type} />
					</FormField>
				))}
			</div>
			{error && (
				<p role="alert" className="mt-2 text-destructive-text">
					{error}
				</p>
			)}
			<div className="mt-3 flex gap-2">
				<Button type="submit" size="sm" variant="secondary">
					Apply filters
				</Button>
				<Button type="reset" size="sm" variant="ghost">
					Clear filters
				</Button>
			</div>
		</form>
	);
}
