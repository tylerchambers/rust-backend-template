import { AlertCircle, CheckCircle2, Loader2 } from "lucide-react";
import type { JSX } from "react";
import { Alert, AlertDescription, AlertTitle } from "../../components/ui/alert";
import { Button } from "../../components/ui/button";
import { cn } from "../../lib/utils";

export function Spinner({ className }: { className?: string }): JSX.Element {
	return (
		<Loader2
			className={cn("size-4 animate-spin", className)}
			aria-hidden="true"
		/>
	);
}

export function LoadingNotice({ text }: { text: string }): JSX.Element {
	return (
		<div
			role="status"
			className="flex items-center gap-2 py-2 text-sm text-muted-foreground"
		>
			<Spinner />
			<span>{text}</span>
		</div>
	);
}

export function StatusNotice({ message }: { message: string }): JSX.Element {
	return (
		<Alert variant="success" role="status">
			<CheckCircle2 aria-hidden="true" />
			<AlertDescription className="text-foreground">{message}</AlertDescription>
		</Alert>
	);
}

export function QueryErrorAlert({
	title,
	message,
	onRetry,
	retrying = false,
	retryLabel = "Retry",
}: {
	title: string;
	message: string;
	onRetry?: () => void;
	retrying?: boolean;
	retryLabel?: string;
}): JSX.Element {
	return (
		<Alert variant="destructive">
			<AlertCircle aria-hidden="true" />
			<AlertTitle>{title}</AlertTitle>
			<AlertDescription>
				<p>{message}</p>
				{onRetry && (
					<Button
						variant="outline"
						size="sm"
						className="mt-1 bg-background"
						disabled={retrying}
						onClick={onRetry}
					>
						{retrying && <Spinner />}
						{retryLabel}
					</Button>
				)}
			</AlertDescription>
		</Alert>
	);
}

export function LoadMoreButton({
	label,
	loading,
	disabled,
	onClick,
}: {
	label: string;
	loading: boolean;
	disabled: boolean;
	onClick: () => void;
}): JSX.Element {
	return (
		<Button
			variant="outline"
			size="sm"
			className="self-start"
			disabled={disabled || loading}
			onClick={onClick}
		>
			{loading && <Spinner />}
			{label}
		</Button>
	);
}
