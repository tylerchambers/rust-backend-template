import { LoadingNotice, QueryErrorAlert } from "@repo/ui/components/feedback";
import { Button } from "@repo/ui/components/ui/button";
import { type JSX, useEffect, useId, useMemo, useRef, useState } from "react";
import type { Captcha } from "../application/captcha";
import {
	type CaptchaAction,
	type CaptchaDriver,
	type CaptchaHandle,
	captchaDriver,
	SIMULATED_TOKEN_LIFETIME_MS,
	simulatedToken,
} from "../infrastructure/captcha";
import { workspaceError } from "../infrastructure/workspaceResponse";

type WidgetProps = {
	action: CaptchaAction;
	generation: number;
	disabled: boolean;
	onToken(token: string | null): void;
};

/** Renders whichever provider the server configured. */
export function CaptchaField({
	captcha,
	disabled = false,
}: {
	captcha: Captcha;
	disabled?: boolean;
}): JSX.Element {
	const { config, action, generation, setToken } = captcha;
	const driver = useMemo(
		() => (config.data ? captchaDriver(config.data) : null),
		[config.data],
	);
	if (config.isPending)
		return <LoadingNotice text="Loading verification check…" />;
	if (config.isError)
		return (
			<QueryErrorAlert
				title="Verification check unavailable"
				message={workspaceError(config.error)}
				onRetry={() => void config.refetch()}
				retrying={config.isFetching}
			/>
		);
	const props = { action, generation, disabled, onToken: setToken };
	return driver ? (
		<ProviderCaptcha driver={driver} {...props} />
	) : (
		<SimulatedCaptcha {...props} />
	);
}

function ProviderCaptcha({
	driver,
	action,
	generation,
	onToken,
}: WidgetProps & { driver: CaptchaDriver }): JSX.Element {
	const container = useRef<HTMLDivElement>(null);
	const handle = useRef<CaptchaHandle | null>(null);
	const [failed, setFailed] = useState(false);
	const [attempt, setAttempt] = useState(0);
	const onTokenRef = useRef(onToken);
	onTokenRef.current = onToken;

	// biome-ignore lint/correctness/useExhaustiveDependencies: `attempt` remounts after a failure.
	useEffect(() => {
		const target = container.current;
		if (!target) return;
		let disposed = false;
		setFailed(false);
		driver(target, action, {
			onToken: (token) => onTokenRef.current(token),
			onError: () => setFailed(true),
		}).then(
			(mounted) => {
				if (disposed) mounted.dispose();
				else handle.current = mounted;
			},
			() => {
				if (!disposed) setFailed(true);
			},
		);
		return () => {
			disposed = true;
			handle.current?.dispose();
			handle.current = null;
			onTokenRef.current(null);
		};
	}, [driver, action, attempt]);

	useEffect(() => {
		if (generation > 0) handle.current?.reset();
	}, [generation]);

	return (
		<div className="space-y-2">
			<div ref={container} />
			{failed && (
				<div className="flex items-center gap-2 text-xs text-destructive-text">
					<span role="alert">
						The verification check could not load or verify. Check your
						connection and try again.
					</span>
					<Button
						type="button"
						size="sm"
						variant="outline"
						onClick={() => setAttempt((current) => current + 1)}
					>
						Retry check
					</Button>
				</div>
			)}
		</div>
	);
}

/** Development stand-in: a checkbox that issues a short-lived synthetic token. */
function SimulatedCaptcha({
	action,
	generation,
	disabled,
	onToken,
}: WidgetProps): JSX.Element {
	const id = useId();
	const [checked, setChecked] = useState(false);
	const [expired, setExpired] = useState(false);
	const onTokenRef = useRef(onToken);
	onTokenRef.current = onToken;

	// biome-ignore lint/correctness/useExhaustiveDependencies: a new generation clears the box.
	useEffect(() => {
		setChecked(false);
		setExpired(false);
	}, [generation]);

	// A hidden widget must not leave a token that its expiry timer no longer tracks.
	useEffect(() => () => onTokenRef.current(null), []);

	useEffect(() => {
		if (!checked) return;
		// Expire just before the server would, as provider widgets do.
		const timer = window.setTimeout(() => {
			setChecked(false);
			setExpired(true);
			onTokenRef.current(null);
		}, SIMULATED_TOKEN_LIFETIME_MS - 5_000);
		return () => window.clearTimeout(timer);
	}, [checked]);

	return (
		<div className="space-y-1 rounded-md border border-dashed p-3">
			<label htmlFor={id} className="flex items-center gap-2 text-sm">
				<input
					id={id}
					type="checkbox"
					className="size-4"
					checked={checked}
					disabled={disabled}
					onChange={(event) => {
						const next = event.currentTarget.checked;
						setChecked(next);
						setExpired(false);
						onToken(next ? simulatedToken(action) : null);
					}}
				/>
				I’m not a robot
			</label>
			{expired && (
				<p className="text-xs text-secondary-foreground">
					Expired. Select it again.
				</p>
			)}
		</div>
	);
}
