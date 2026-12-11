import { LoadingNotice, QueryErrorAlert } from "@repo/ui/components/feedback";
import { Button } from "@repo/ui/components/ui/button";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuLabel,
	DropdownMenuSeparator,
	DropdownMenuTrigger,
} from "@repo/ui/components/ui/dropdown-menu";
import { Link, useNavigate } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";
import { type JSX, type ReactNode, useEffect, useRef } from "react";
import {
	AccountSessionProvider,
	SessionVerifyingProvider,
	useAccountActivity,
	useAccountSession,
} from "../application/accountSession";
import { useIdentity } from "../application/authentication";
import { authenticationMessage } from "../infrastructure/authentication";
import { NotificationBell } from "./notifications/NotificationBell";
import { ProjectDesk } from "./ProjectDesk";
import { SignIn } from "./SignIn";

function ProfileMenu({
	email,
	onLogout,
}: {
	email: string;
	onLogout: () => void;
}): JSX.Element {
	return (
		<DropdownMenu>
			<DropdownMenuTrigger asChild>
				<Button
					variant="ghost"
					className="max-w-full min-w-0 shrink"
					aria-label={`Profile: ${email}`}
				>
					<span className="truncate">{email}</span>
					<ChevronDown aria-hidden="true" />
				</Button>
			</DropdownMenuTrigger>
			<DropdownMenuContent align="end">
				<DropdownMenuLabel className="truncate">{email}</DropdownMenuLabel>
				<DropdownMenuSeparator />
				<DropdownMenuItem asChild>
					<Link to="/invites">Invitations</Link>
				</DropdownMenuItem>
				<DropdownMenuItem asChild>
					<Link to="/account/settings">Account settings</Link>
				</DropdownMenuItem>
				<DropdownMenuSeparator />
				<DropdownMenuItem onSelect={onLogout}>Sign out</DropdownMenuItem>
			</DropdownMenuContent>
		</DropdownMenu>
	);
}

function AccountWorkspace({
	checking,
	children,
}: {
	checking: boolean;
	children: ReactNode;
}): JSX.Element {
	const { account } = useAccountSession();
	const { changingSession, logout } = useAccountActivity();
	const workspaceRef = useRef<HTMLDivElement | null>(null);
	const savedFocusRef = useRef<HTMLElement | null>(null);
	const wasVerifyingRef = useRef(false);

	const verifying = checking || logout.isPending || changingSession;

	useEffect(() => {
		if (wasVerifyingRef.current && !verifying) {
			const target = savedFocusRef.current;
			if (
				target?.isConnected &&
				workspaceRef.current?.contains(target) &&
				!target.matches(":disabled") &&
				(document.activeElement === document.body ||
					document.activeElement === null)
			) {
				target.focus({ preventScroll: true });
			}
		}
		wasVerifyingRef.current = verifying;
	}, [verifying]);

	return (
		<SessionVerifyingProvider verifying={verifying}>
			<ProjectDesk
				profile={
					!verifying && (
						<>
							<NotificationBell />
							<ProfileMenu
								email={account.email}
								onLogout={() => logout.mutate()}
							/>
						</>
					)
				}
			>
				{verifying && (
					<LoadingNotice
						text={
							logout.isPending
								? "Signing out…"
								: changingSession
									? "Updating sessions…"
									: "Checking your session…"
						}
					/>
				)}
				<div
					ref={workspaceRef}
					hidden={verifying}
					inert={verifying}
					onFocusCapture={(event) => {
						if (!verifying && event.target instanceof HTMLElement) {
							savedFocusRef.current = event.target;
						}
					}}
					onBlurCapture={(event) => {
						if (
							!verifying &&
							(!event.relatedTarget ||
								!(event.relatedTarget instanceof Node) ||
								!workspaceRef.current?.contains(event.relatedTarget))
						) {
							savedFocusRef.current = null;
						}
					}}
				>
					<div className="space-y-6">
						{logout.isError && (
							<QueryErrorAlert
								title="Sign-out not confirmed"
								message={authenticationMessage(logout.error)}
							/>
						)}
						{children}
					</div>
				</div>
			</ProjectDesk>
		</SessionVerifyingProvider>
	);
}

export function SessionGate({
	children,
}: {
	children: ReactNode;
}): JSX.Element {
	const { identity, recheck } = useIdentity();
	const navigate = useNavigate();
	const hadAccount = useRef(false);

	useEffect(() => {
		if (identity.data) {
			hadAccount.current = true;
		} else if (identity.data === null && hadAccount.current) {
			hadAccount.current = false;
			void navigate({ to: "/", replace: true });
		}
	}, [identity.data, navigate]);

	let content: ReactNode;
	if (identity.isPending) {
		content = <LoadingNotice text="Checking your session…" />;
	} else if (identity.isError) {
		content = (
			<div className="mx-auto w-full max-w-md">
				<QueryErrorAlert
					title="Could not verify your session"
					message={authenticationMessage(identity.error)}
					retryLabel="Try again"
					retrying={identity.isFetching}
					onRetry={() => void recheck()}
				/>
			</div>
		);
	} else if (identity.data === null) {
		content = <SignIn checking={identity.isFetching} />;
	} else {
		return (
			<AccountSessionProvider
				account={identity.data}
				identityUpdatedAt={identity.dataUpdatedAt}
				recheck={recheck}
			>
				<AccountWorkspace checking={identity.isFetching}>
					{children}
				</AccountWorkspace>
			</AccountSessionProvider>
		);
	}
	return <ProjectDesk>{content}</ProjectDesk>;
}
