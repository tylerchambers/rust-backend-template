import { queryOptions } from "@tanstack/react-query";
import type { CustomerClient } from "rust-backend-template-sdk";
import { z } from "zod";
import { workspaceBody } from "./workspaceResponse";

/**
 * Provider-neutral CAPTCHA for the browser. The server picks the provider
 * (`GET /v1/captcha`). Each provider has a driver here that owns script
 * loading, rendering, token expiry and reset. Forms see only `CaptchaDriver`.
 * Every token is single use: the server spends it even when the operation then
 * fails, so callers reset the widget after every submission.
 */
export type CaptchaAction = "sign_in" | "email_change" | "invitation";

const captchaConfig = z.discriminatedUnion("provider", [
	z.object({ provider: z.literal("recaptcha"), site_key: z.string().min(1) }),
	z.object({ provider: z.literal("hcaptcha"), site_key: z.string().min(1) }),
	z.object({ provider: z.literal("simulated") }),
]);
export type CaptchaConfig = z.output<typeof captchaConfig>;

export const captchaConfigKey = ["captcha-config"] as const;

export function captchaConfigQuery(client: CustomerClient) {
	return queryOptions({
		queryKey: captchaConfigKey,
		queryFn: async ({ signal }) =>
			captchaConfig.parse(
				workspaceBody(await client.GET("/v1/captcha", { signal })),
			),
		// Provider changes need a server restart; reload picks them up.
		staleTime: Number.POSITIVE_INFINITY,
	});
}

export type CaptchaCallbacks = {
	/** A fresh token, or `null` when it expired or the widget failed. */
	onToken(token: string | null): void;
	/** The widget could not load or verify. The user should retry. */
	onError(): void;
};

export interface CaptchaHandle {
	reset(): void;
	dispose(): void;
}

/** Mounts one widget into `container` for `action`. */
export type CaptchaDriver = (
	container: HTMLElement,
	action: CaptchaAction,
	callbacks: CaptchaCallbacks,
) => Promise<CaptchaHandle>;

/** The server rejects simulated tokens older than this, as providers do. */
export const SIMULATED_TOKEN_LIFETIME_MS = 120_000;

/** `sim1.<action>.<issued_unix_ms>.<32 hex>`; see `SimulatedVerifier` in Rust. */
export function simulatedToken(
	action: CaptchaAction,
	now = Date.now(),
): string {
	const nonce = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) =>
		b.toString(16).padStart(2, "0"),
	).join("");
	return `sim1.${action}.${now}.${nonce}`;
}

/** The subset of the reCAPTCHA v2 and hCaptcha explicit-render APIs we use. */
type WidgetApi = {
	render(container: HTMLElement, params: Record<string, unknown>): unknown;
	reset(id?: unknown): void;
	remove?(id: unknown): void;
};

type ScriptProvider = {
	src: string;
	api(): WidgetApi | undefined;
	/** Resolves once the API is callable after its script has loaded. */
	ready(api: WidgetApi): Promise<void>;
};

const recaptcha: ScriptProvider = {
	src: "https://www.google.com/recaptcha/api.js?render=explicit",
	api: () => (window as { grecaptcha?: WidgetApi }).grecaptcha,
	ready: (api) =>
		new Promise((resolve) =>
			(api as WidgetApi & { ready(cb: () => void): void }).ready(resolve),
		),
};

const hcaptcha: ScriptProvider = {
	src: "https://js.hcaptcha.com/1/api.js?render=explicit&recaptchacompat=off",
	api: () => (window as { hcaptcha?: WidgetApi }).hcaptcha,
	ready: async () => {},
};

const scripts = new Map<string, Promise<void>>();

function loadScript(src: string): Promise<void> {
	let loading = scripts.get(src);
	if (!loading) {
		loading = new Promise<void>((resolve, reject) => {
			const script = document.createElement("script");
			script.src = src;
			script.async = true;
			script.onload = () => resolve();
			script.onerror = () => {
				// Let a later mount try again rather than caching the failure.
				scripts.delete(src);
				script.remove();
				reject(new Error("CAPTCHA script failed to load"));
			};
			document.head.append(script);
		});
		scripts.set(src, loading);
	}
	return loading;
}

function scriptDriver(
	provider: ScriptProvider,
	siteKey: string,
): CaptchaDriver {
	return async (container, _action, { onToken, onError }) => {
		await loadScript(provider.src);
		const api = provider.api();
		if (!api) throw new Error("CAPTCHA API unavailable");
		await provider.ready(api);
		const id = api.render(container, {
			sitekey: siteKey,
			callback: (token: string) => onToken(token),
			"expired-callback": () => onToken(null),
			"error-callback": () => {
				onToken(null);
				onError();
			},
		});
		return {
			reset: () => api.reset(id),
			dispose: () => {
				api.remove?.(id);
				container.replaceChildren();
			},
		};
	};
}

/** The driver for script-based providers. The simulated provider renders in React. */
export function captchaDriver(config: CaptchaConfig): CaptchaDriver | null {
	switch (config.provider) {
		case "recaptcha":
			return scriptDriver(recaptcha, config.site_key);
		case "hcaptcha":
			return scriptDriver(hcaptcha, config.site_key);
		case "simulated":
			return null;
	}
}

/** Whether a failed response means the CAPTCHA itself was rejected. */
export function isCaptchaRejection(status: number, error: unknown): boolean {
	if (status !== 400) return false;
	let body = error;
	if (typeof body === "string") {
		try {
			body = JSON.parse(body);
		} catch {
			return false;
		}
	}
	return z.object({ code: z.literal("captcha_failed") }).safeParse(body)
		.success;
}

export const captchaRejectedMessage =
	"The verification check failed or expired. Complete it again and resubmit.";
