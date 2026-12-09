import { ConfirmationDialog } from "@repo/ui/components/confirmation-dialog";
import { QueryErrorAlert } from "@repo/ui/components/feedback";
import { useMutation } from "@tanstack/react-query";
import { type JSX, type RefObject, useRef } from "react";
import { useSessionVerifying } from "../application/accountSession";
import { workspaceError } from "../infrastructure/workspaceResponse";

type Props = {
	destructive?: boolean;
	label: string;
	description: string;
	submit: () => Promise<void>;
	onSuccess: () => void;
	onCancel: () => void;
	fallbackFocusRef?: RefObject<HTMLElement | null>;
};

export function ConfirmAction({
	destructive = false,
	label,
	description,
	submit,
	onSuccess,
	onCancel,
	fallbackFocusRef,
}: Props): JSX.Element {
	const verifying = useSessionVerifying();
	const submitting = useRef(false);
	const confirm = useMutation({
		mutationFn: submit,
		onSuccess,
		onSettled: () => {
			submitting.current = false;
		},
	});

	function handleConfirm(): void {
		if (submitting.current || confirm.isPending || verifying) return;
		submitting.current = true;
		confirm.mutate();
	}

	return (
		<ConfirmationDialog
			label={label}
			description={description}
			destructive={destructive}
			pending={confirm.isPending}
			suspended={verifying}
			onConfirm={handleConfirm}
			onCancel={onCancel}
			fallbackFocusRef={fallbackFocusRef}
		>
			{confirm.isError && (
				<QueryErrorAlert
					title="Action failed"
					message={workspaceError(confirm.error)}
				/>
			)}
		</ConfirmationDialog>
	);
}
