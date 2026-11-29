import { useMutation } from "@tanstack/react-query";
import { type JSX, useEffect, useRef, useState } from "react";
import { useSessionVerifying } from "../application/accountSession";
import { Button } from "../components/ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "../components/ui/dialog";
import { workspaceError } from "../infrastructure/workspaceResponse";
import { cn } from "../lib/utils";
import { QueryErrorAlert, Spinner } from "./shared/Feedback";

type Props = {
	destructive?: boolean;
	label: string;
	description: string;
	submit: () => Promise<void>;
	onSuccess: () => void;
	onCancel: () => void;
};

export function ConfirmAction({
	destructive = false,
	label,
	description,
	submit,
	onSuccess,
	onCancel,
}: Props): JSX.Element {
	const verifying = useSessionVerifying();
	const submitting = useRef(false);
	const cancelRef = useRef<HTMLButtonElement | null>(null);
	const wasVerifying = useRef(verifying);
	const [opener] = useState(() => document.activeElement);

	useEffect(() => {
		if (wasVerifying.current && !verifying) {
			cancelRef.current?.focus({ preventScroll: true });
		}
		wasVerifying.current = verifying;
	}, [verifying]);

	useEffect(
		() => () => {
			queueMicrotask(() => {
				if (
					opener instanceof HTMLElement &&
					opener.isConnected &&
					!opener.matches(":disabled") &&
					(document.activeElement === document.body ||
						document.activeElement === null)
				) {
					opener.focus({ preventScroll: true });
				}
			});
		},
		[opener],
	);

	const confirm = useMutation({
		mutationFn: submit,
		networkMode: "always",
		retry: false,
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

	function handleDismiss(): void {
		if (!confirm.isPending && !verifying) {
			onCancel();
		}
	}

	return (
		<Dialog
			open
			modal={!verifying}
			onOpenChange={(open) => {
				if (!open) handleDismiss();
			}}
		>
			<DialogContent
				overlayClassName={verifying ? "hidden" : undefined}
				className={cn(verifying && "hidden")}
				onOpenAutoFocus={(event) => {
					event.preventDefault();
					if (!verifying) {
						cancelRef.current?.focus({ preventScroll: true });
					}
				}}
				onCloseAutoFocus={(event) => {
					event.preventDefault();
				}}
				onEscapeKeyDown={(event) => {
					if (confirm.isPending || verifying) {
						event.preventDefault();
					}
				}}
				onPointerDownOutside={(event) => {
					if (confirm.isPending || verifying) {
						event.preventDefault();
					}
				}}
				onInteractOutside={(event) => {
					if (confirm.isPending || verifying) {
						event.preventDefault();
					}
				}}
			>
				<DialogHeader>
					<DialogTitle>{label}</DialogTitle>
					<DialogDescription>{description}</DialogDescription>
				</DialogHeader>
				{confirm.isError && (
					<QueryErrorAlert
						title="Action failed"
						message={workspaceError(confirm.error)}
					/>
				)}
				<DialogFooter>
					<Button
						ref={cancelRef}
						variant="outline"
						disabled={confirm.isPending || verifying}
						onClick={handleDismiss}
					>
						Cancel
					</Button>
					<Button
						variant={destructive ? "destructive" : "default"}
						disabled={confirm.isPending || verifying}
						onClick={handleConfirm}
					>
						{confirm.isPending && <Spinner />}
						{label}
					</Button>
				</DialogFooter>
			</DialogContent>
		</Dialog>
	);
}
