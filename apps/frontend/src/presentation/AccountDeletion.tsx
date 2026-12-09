import { Link } from "@tanstack/react-router";
import { type JSX, type RefObject, useRef, useState } from "react";
import { useSessionVerifying } from "../application/accountSession";
import { useAccountDeletion } from "../application/accountSettings";
import { Button } from "../components/ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "../components/ui/dialog";
import {
	Table,
	TableBody,
	TableCell,
	TableHead,
	TableHeader,
	TableRow,
} from "../components/ui/table";
import type { DeletionBlocker } from "../infrastructure/authentication";
import { workspaceError } from "../infrastructure/workspaceResponse";
import { ConfirmAction } from "./ConfirmAction";
import { LoadingNotice, QueryErrorAlert } from "./shared/Feedback";
import { SectionHeader } from "./shared/PageHeader";

type BlockerAction = "delete" | "restore";
type Selection = {
	action: BlockerAction;
	blocker: DeletionBlocker;
	confirming: boolean;
};

function BlockerRow({
	blocker,
	disabled,
	onChoose,
	returnAction,
	returnFocusRef,
}: {
	blocker: DeletionBlocker;
	disabled: boolean;
	onChoose: (action: BlockerAction) => void;
	returnAction: BlockerAction | undefined;
	returnFocusRef: RefObject<HTMLButtonElement | null>;
}): JSX.Element {
	return (
		<TableRow>
			<TableCell className="px-2 wrap-anywhere sm:px-4">
				{blocker.name}
				{blocker.archived && " (archived)"}
			</TableCell>
			<TableCell className="w-px px-2 sm:px-4">
				<div className="flex items-center justify-end gap-1">
					{blocker.archived ? (
						<Button
							ref={returnAction === "restore" ? returnFocusRef : undefined}
							size="sm"
							variant="outline"
							disabled={disabled}
							onClick={() => onChoose("restore")}
						>
							Restore organization
						</Button>
					) : (
						<Button asChild size="sm" variant="outline">
							<Link
								to="/organizations/$organizationId/settings"
								params={{ organizationId: blocker.id }}
							>
								Settings
							</Link>
						</Button>
					)}
					{blocker.onlyMember && (
						<Button
							ref={returnAction === "delete" ? returnFocusRef : undefined}
							size="sm"
							variant="destructive"
							disabled={disabled}
							onClick={() => onChoose("delete")}
						>
							Delete
						</Button>
					)}
				</div>
			</TableCell>
		</TableRow>
	);
}

function DeletionReview({
	onClose,
}: {
	onClose: () => void;
}): JSX.Element | null {
	const {
		account,
		blockers,
		deleteOrganization,
		restoreOrganization,
		deleteAccount,
	} = useAccountDeletion();
	const verifying = useSessionVerifying();
	const [selection, setSelection] = useState<Selection | null>(null);
	const cancelRef = useRef<HTMLButtonElement>(null);
	const returnFocusRef = useRef<HTMLButtonElement>(null);
	const reviewed = blockers.isSuccess && blockers.isFetchedAfterMount;
	if (selection) {
		const { blocker, action } = selection;
		const current =
			reviewed && blockers.data.find((row) => row.id === blocker.id);
		if (
			!current ||
			current.name !== blocker.name ||
			current.archived !== blocker.archived ||
			current.onlyMember !== blocker.onlyMember
		) {
			// Never carry consent across a change to the reviewed row.
			setSelection(null);
		} else if (selection.confirming) {
			const deleting = action === "delete";
			return (
				<ConfirmAction
					key={`${blocker.id}:${action}`}
					destructive={deleting}
					label={
						deleting
							? "Permanently delete organization"
							: "Restore organization"
					}
					description={
						deleting
							? `Delete ${blocker.name}? All of its projects and their data will be permanently lost. This cannot be undone.`
							: `Restore ${blocker.name} so members can access it again? You can then appoint another administrator in Settings.`
					}
					submit={() =>
						deleting
							? deleteOrganization(blocker)
							: restoreOrganization(blocker.id)
					}
					onCancel={() => setSelection({ ...selection, confirming: false })}
					onSuccess={() =>
						setSelection((pending) => (pending === selection ? null : pending))
					}
				/>
			);
		}
	}
	if (reviewed && !blockers.data.length) {
		return (
			<ConfirmAction
				key="account"
				destructive
				label="Permanently delete account"
				description={`Permanently delete the account for ${account.email}? This removes your memberships and signs out every session. Signing in later creates a new account.`}
				submit={deleteAccount}
				onCancel={onClose}
				onSuccess={onClose}
			/>
		);
	}
	// The workspace is hidden during identity checks. The dialog portal is outside it.
	if (verifying) return null;
	return (
		<Dialog
			open
			onOpenChange={(open) => {
				if (!open) onClose();
			}}
		>
			<DialogContent
				className="max-h-[calc(100dvh-2rem)] max-w-2xl grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:p-6"
				onOpenAutoFocus={(event) => {
					event.preventDefault();
					const target = returnFocusRef.current;
					(target && !target.disabled ? target : cancelRef.current)?.focus();
				}}
				onCloseAutoFocus={(event) => event.preventDefault()}
			>
				<DialogHeader>
					<DialogTitle>Review account deletion</DialogTitle>
					<DialogDescription>
						{reviewed
							? "You're the only active administrator of the organizations below. Appoint another administrator in Settings before deleting your account. If you're the only member, you can delete the organization instead."
							: "Review your organizations before deleting your account."}
					</DialogDescription>
				</DialogHeader>
				{blockers.isError ? (
					<QueryErrorAlert
						title="Couldn't check which organizations need an administrator"
						message={workspaceError(blockers.error)}
						onRetry={() => void blockers.refetch()}
						retrying={blockers.isFetching}
					/>
				) : !reviewed ? (
					<LoadingNotice text="Checking organizations…" />
				) : (
					<Table aria-label="Blocking organizations">
						<TableHeader>
							<TableRow>
								<TableHead scope="col" className="px-2 sm:px-4">
									Organization
								</TableHead>
								<TableHead scope="col" className="px-2 text-right sm:px-4">
									Actions
								</TableHead>
							</TableRow>
						</TableHeader>
						<TableBody>
							{blockers.data.map((blocker) => (
								<BlockerRow
									key={blocker.id}
									blocker={blocker}
									disabled={blockers.isFetching}
									onChoose={(action) =>
										setSelection({ blocker, action, confirming: true })
									}
									returnAction={
										selection?.blocker.id === blocker.id
											? selection.action
											: undefined
									}
									returnFocusRef={returnFocusRef}
								/>
							))}
						</TableBody>
					</Table>
				)}
				<DialogFooter>
					<Button ref={cancelRef} variant="outline" onClick={onClose}>
						Cancel
					</Button>
				</DialogFooter>
			</DialogContent>
		</Dialog>
	);
}

export function AccountDeletion(): JSX.Element {
	const [reviewing, setReviewing] = useState(false);
	const opener = useRef<HTMLButtonElement>(null);
	const verifying = useSessionVerifying();
	function close(): void {
		setReviewing(false);
		requestAnimationFrame(() => opener.current?.focus());
	}
	return (
		<section aria-label="Account deletion" className="space-y-3">
			<SectionHeader title="Delete account" />
			<Button
				ref={opener}
				variant="destructive"
				disabled={verifying}
				onClick={() => setReviewing(true)}
			>
				Delete account
			</Button>
			{reviewing && <DeletionReview onClose={close} />}
		</section>
	);
}
