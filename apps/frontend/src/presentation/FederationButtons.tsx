import { QueryErrorAlert } from "@repo/ui/components/feedback";
import { Button } from "@repo/ui/components/ui/button";
import { useMutation, useQuery } from "@tanstack/react-query";
import type { JSX } from "react";
import type { FederationIntent } from "rust-backend-template-sdk";
import { useFederation } from "../application/backend";
import { workspaceError } from "../infrastructure/workspaceResponse";

export function StartFederation({
	connection,
	intent,
	label,
	disabled = false,
}: {
	connection: string;
	intent: FederationIntent;
	label: string;
	disabled?: boolean;
}): JSX.Element {
	const api = useFederation();
	const start = useMutation({
		mutationFn: () => api.start(connection, intent),
		onSuccess: (url) => window.location.assign(url),
	});
	return (
		<>
			<Button
				type="button"
				variant="outline"
				disabled={disabled || start.isPending}
				onClick={() => start.mutate()}
			>
				{label}
			</Button>
			{start.isError && (
				<QueryErrorAlert
					title="Could not continue"
					message={workspaceError(start.error)}
				/>
			)}
		</>
	);
}
export function PublicConnections({
	disabled,
}: {
	disabled: boolean;
}): JSX.Element | null {
	const api = useFederation();
	const list = useQuery({
		queryKey: ["federation", "public"],
		queryFn: ({ signal }) => api.connections(signal),
	});
	if (list.isError)
		return (
			<QueryErrorAlert
				title="Other sign-in methods unavailable"
				message="You can still sign in by email."
				onRetry={() => void list.refetch()}
			/>
		);
	if (!list.data?.length) return null;
	return (
		<div className="mt-4 flex flex-wrap gap-2">
			{list.data.map((c) => (
				<StartFederation
					key={c.id}
					connection={c.id}
					intent={{ purpose: "sign_in" }}
					label={`Continue with ${c.label}`}
					disabled={disabled}
				/>
			))}
		</div>
	);
}
