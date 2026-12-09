import {
	type JSX,
	type ReactNode,
	type RefObject,
	useEffect,
	useRef,
	useState,
} from "react";
import { Spinner } from "./feedback";
import { Button } from "./ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "./ui/dialog";

type Props = {
	label: string;
	description: string;
	destructive?: boolean;
	pending: boolean;
	suspended?: boolean;
	onConfirm: () => void;
	onCancel: () => void;
	fallbackFocusRef?: RefObject<HTMLElement | null> | undefined;
	children?: ReactNode;
};

export function ConfirmationDialog({
	label,
	description,
	destructive = false,
	pending,
	suspended = false,
	onConfirm,
	onCancel,
	fallbackFocusRef,
	children,
}: Props): JSX.Element {
	const cancelRef = useRef<HTMLButtonElement>(null);
	const wasSuspended = useRef(suspended);
	const [opener] = useState(() => document.activeElement);
	const locked = pending || suspended;

	useEffect(() => {
		if (wasSuspended.current && !suspended) {
			cancelRef.current?.focus({ preventScroll: true });
		}
		wasSuspended.current = suspended;
	}, [suspended]);

	useEffect(
		() => () => {
			queueMicrotask(() => {
				if (
					document.activeElement !== document.body &&
					document.activeElement !== null
				) {
					return;
				}
				if (
					opener instanceof HTMLElement &&
					opener.isConnected &&
					!opener.matches(":disabled")
				) {
					opener.focus({ preventScroll: true });
					return;
				}
				const fallback = fallbackFocusRef?.current;
				if (fallback?.isConnected && !fallback.matches(":disabled")) {
					fallback.focus({ preventScroll: true });
				}
			});
		},
		[opener, fallbackFocusRef],
	);

	function preventLockedDismissal(event: Event): void {
		if (locked) event.preventDefault();
	}

	return (
		<Dialog
			open
			modal={!suspended}
			onOpenChange={(open) => {
				if (!open && !locked) onCancel();
			}}
		>
			<DialogContent
				overlayClassName={suspended ? "hidden" : undefined}
				className={suspended ? "hidden" : undefined}
				onOpenAutoFocus={(event) => {
					event.preventDefault();
					if (!suspended) cancelRef.current?.focus({ preventScroll: true });
				}}
				onCloseAutoFocus={(event) => event.preventDefault()}
				onEscapeKeyDown={preventLockedDismissal}
				onPointerDownOutside={preventLockedDismissal}
				onInteractOutside={preventLockedDismissal}
			>
				<DialogHeader>
					<DialogTitle>{label}</DialogTitle>
					<DialogDescription>{description}</DialogDescription>
				</DialogHeader>
				{children}
				<DialogFooter>
					<Button
						ref={cancelRef}
						variant="outline"
						disabled={locked}
						onClick={onCancel}
					>
						Cancel
					</Button>
					<Button
						variant={destructive ? "destructive" : "default"}
						disabled={locked}
						onClick={onConfirm}
					>
						{pending && <Spinner />}
						{label}
					</Button>
				</DialogFooter>
			</DialogContent>
		</Dialog>
	);
}
