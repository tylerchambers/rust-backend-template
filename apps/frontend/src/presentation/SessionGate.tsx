import { Link, useNavigate } from "@tanstack/react-router";
import { ChevronDown, LogOut, Mail, Settings } from "lucide-react";
import {
	type FormEvent,
	type JSX,
	type ReactNode,
	useEffect,
	useId,
	useRef,
} from "react";
import {
	AccountSessionProvider,
	SessionVerifyingProvider,
	useAccountActivity,
	useAccountSession,
} from "../application/accountSession";
import { useIdentity, useSignInLink } from "../application/authentication";
import { Avatar, AvatarFallback } from "../components/ui/avatar";
import { Button } from "../components/ui/button";
import {
	Card,
	CardContent,
	CardDescription,
	CardHeader,
	CardTitle,
} from "../components/ui/card";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuLabel,
	DropdownMenuSeparator,
	DropdownMenuTrigger,
} from "../components/ui/dropdown-menu";
import { Input } from "../components/ui/input";
import { authenticationMessage } from "../infrastructure/authentication";
import { NotificationBell } from "./notifications/NotificationBell";
import { ProjectDesk } from "./ProjectDesk";
import { LoadingNotice, QueryErrorAlert, Spinner } from "./shared/Feedback";
import { FormField } from "./shared/FormField";

function emailInitial(email: string): string {
	return (email.trim().charAt(0) || "?").toUpperCase();
}

function SignIn({ checking }: { checking: boolean }): JSX.Element {
	const { request, requestLink } = useSignInLink(checking);
	const emailId = useId();
	const emailInputRef = useRef<HTMLInputElement | null>(null);
	const resetButtonRef = useRef<HTMLButtonElement | null>(null);
	const previousSuccess = useRef(false);

	useEffect(() => {
		if (request.isSuccess && !previousSuccess.current) {
			resetButtonRef.current?.focus({ preventScroll: true });
		} else if (!request.isSuccess && previousSuccess.current) {
			emailInputRef.current?.focus({ preventScroll: true });
		}
		previousSuccess.current = request.isSuccess;
	}, [request.isSuccess]);

	function submit(event: FormEvent<HTMLFormElement>): void {
		event.preventDefault();
		const email = new FormData(event.currentTarget).get("email");
		if (typeof email === "string") requestLink(email);
	}

	return (
		<Card className="mx-auto w-full max-w-md">
			<CardHeader>
				<CardTitle>
					<h1 className="text-xl font-semibold tracking-tight">
						{request.isSuccess ? "Check your inbox" : "Sign in"}
					</h1>
				</CardTitle>
				{!request.isSuccess && (
					<CardDescription>
						Enter your email address to receive a one-time sign-in link.
					</CardDescription>
				)}
			</CardHeader>
			<CardContent>
				{request.isSuccess ? (
					<div className="space-y-4">
						<div
							role="status"
							className="flex items-start gap-2.5 rounded-md border border-success-border bg-success-subtle px-3.5 py-3 text-sm text-foreground"
						>
							<Mail
								className="mt-0.5 size-4 shrink-0 text-success"
								aria-hidden="true"
							/>
							<p>
								Open the sign-in link sent to{" "}
								<strong className="font-medium">{request.variables}</strong>.
							</p>
						</div>
						<Button
							ref={resetButtonRef}
							variant="outline"
							onClick={() => request.reset()}
						>
							Use a different email
						</Button>
					</div>
				) : (
					<form onSubmit={submit} className="space-y-4">
						<FormField id={emailId} label="Email address" required>
							<Input
								id={emailId}
								ref={emailInputRef}
								name="email"
								type="email"
								required
								maxLength={254}
								autoComplete="email"
								autoCapitalize="none"
								spellCheck={false}
								placeholder="you@example.com"
								disabled={request.isPending}
								aria-invalid={request.isError || undefined}
								onChange={() => {
									if (request.isError) request.reset();
								}}
							/>
						</FormField>
						{request.isError && (
							<QueryErrorAlert
								title="Could not request a sign-in link"
								message={authenticationMessage(request.error)}
							/>
						)}
						<Button
							type="submit"
							disabled={checking || request.isPending}
							className="w-full sm:w-auto"
						>
							{request.isPending && <Spinner />}
							Send sign-in link
						</Button>
					</form>
				)}
			</CardContent>
		</Card>
	);
}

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
					size="sm"
					className="max-w-full min-w-0 gap-2 px-2 font-normal"
					aria-label={`Profile: ${email}`}
				>
					<Avatar className="size-6" aria-hidden="true">
						<AvatarFallback>{emailInitial(email)}</AvatarFallback>
					</Avatar>
					<span className="truncate text-sm font-medium text-foreground">
						{email}
					</span>
					<ChevronDown
						className="size-3.5 shrink-0 text-muted-foreground"
						aria-hidden="true"
					/>
				</Button>
			</DropdownMenuTrigger>
			<DropdownMenuContent align="end">
				<DropdownMenuLabel className="truncate font-normal">
					{email}
				</DropdownMenuLabel>
				<DropdownMenuSeparator />
				<DropdownMenuItem asChild>
					<Link to="/account/settings">
						<Settings aria-hidden="true" />
						Account settings
					</Link>
				</DropdownMenuItem>
				<DropdownMenuSeparator />
				<DropdownMenuItem variant="destructive" onSelect={onLogout}>
					<LogOut aria-hidden="true" />
					Log out
				</DropdownMenuItem>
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
					title="Session check unavailable"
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
