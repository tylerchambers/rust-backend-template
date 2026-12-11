import { afterEach, expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { createCustomerClient } from "rust-backend-template-sdk";
import {
	type CaptchaConfig,
	captchaConfigQuery,
	captchaDriver,
	isCaptchaRejection,
	simulatedToken,
} from "../src/infrastructure/captcha";
import { createInvitation } from "../src/infrastructure/invitations";
import { workspaceError } from "../src/infrastructure/workspaceResponse";

const origin = "https://workspace.test";

function serve(handler: (request: Request) => Response | Promise<Response>) {
	const client = createCustomerClient({
		baseUrl: origin,
		csrfToken: () => "csrf",
	});
	client.use({ onRequest: ({ request }) => handler(request) });
	return client;
}

async function config(body: unknown): Promise<CaptchaConfig> {
	const client = serve(() => Response.json(body));
	return new QueryClient().fetchQuery(captchaConfigQuery(client));
}

test("simulated tokens use the exact format the server verifies", () => {
	const token = simulatedToken("email_change", 1_800_000_000_000);
	expect(token).toMatch(/^sim1\.email_change\.1800000000000\.[0-9a-f]{32}$/);
	expect(simulatedToken("sign_in")).not.toBe(simulatedToken("sign_in"));
});

test("the server's provider choice is validated and never needs a secret", async () => {
	expect(await config({ provider: "simulated" })).toEqual({
		provider: "simulated",
	});
	expect(await config({ provider: "hcaptcha", site_key: "public" })).toEqual({
		provider: "hcaptcha",
		site_key: "public",
	});
	for (const invalid of [
		{ provider: "turnstile", site_key: "public" },
		{ provider: "recaptcha" },
		{ provider: "recaptcha", site_key: "" },
	]) {
		await expect(config(invalid)).rejects.toThrow();
	}
});

test("only a captcha_failed 400 counts as a CAPTCHA rejection", () => {
	expect(isCaptchaRejection(400, { code: "captcha_failed" })).toBe(true);
	expect(isCaptchaRejection(400, '{"code":"captcha_failed"}')).toBe(true);
	expect(isCaptchaRejection(400, { code: "invalid_input" })).toBe(false);
	expect(isCaptchaRejection(400, "not json")).toBe(false);
	expect(isCaptchaRejection(503, { code: "captcha_failed" })).toBe(false);
});

test("a rejected invitation CAPTCHA has its own message", async () => {
	const client = serve(() =>
		Response.json({ code: "captcha_failed" }, { status: 400 }),
	);
	try {
		await createInvitation(
			client,
			"019d2fa2-99f8-7d09-87ba-12df307e99ed",
			{ email: "person@localhost", isAdmin: false },
			"spent",
		);
		throw new Error("Expected the invitation to be rejected.");
	} catch (error) {
		expect(workspaceError(error)).toContain(
			"verification check failed or expired",
		);
	}
});

test("the simulated provider renders in React; vendors get script drivers", () => {
	expect(captchaDriver({ provider: "simulated" })).toBeNull();
	expect(typeof captchaDriver({ provider: "recaptcha", site_key: "k" })).toBe(
		"function",
	);
	expect(typeof captchaDriver({ provider: "hcaptcha", site_key: "k" })).toBe(
		"function",
	);
});

const globals = globalThis as Record<string, unknown>;
const saved = { window: globals.window, document: globals.document };
afterEach(() => {
	globals.window = saved.window;
	globals.document = saved.document;
	delete globals.hcaptcha;
});

test("a script driver loads the vendor once and relays token, expiry, reset and removal", async () => {
	const appended: { src: string }[] = [];
	const calls: unknown[][] = [];
	let params: Record<string, (token?: string) => void> = {};
	globals.window = globalThis;
	globals.document = {
		createElement: () => ({}),
		head: {
			append(script: { src: string; onload?: () => void }) {
				appended.push(script);
				globals.hcaptcha = {
					render: (_: unknown, options: typeof params) => {
						params = options;
						return "widget-1";
					},
					reset: (id: unknown) => calls.push(["reset", id]),
					remove: (id: unknown) => calls.push(["remove", id]),
				};
				queueMicrotask(() => script.onload?.());
			},
		},
	};
	const driver = captchaDriver({ provider: "hcaptcha", site_key: "public" });
	if (!driver) throw new Error("Expected a driver.");
	const tokens: (string | null)[] = [];
	let errors = 0;
	const container = { replaceChildren: () => calls.push(["cleared"]) };
	const callbacks = {
		onToken: (token: string | null) => tokens.push(token),
		onError: () => {
			errors += 1;
		},
	};
	const handle = await driver(
		container as unknown as HTMLElement,
		"invitation",
		callbacks,
	);
	await driver(container as unknown as HTMLElement, "invitation", callbacks);
	expect(appended.map((script) => script.src)).toEqual([
		"https://js.hcaptcha.com/1/api.js?render=explicit&recaptchacompat=off",
	]);
	params.callback?.("vendor-token");
	params["expired-callback"]?.();
	params["error-callback"]?.();
	expect(tokens).toEqual(["vendor-token", null, null]);
	expect(errors).toBe(1);
	handle.reset();
	handle.dispose();
	expect(calls).toEqual([
		["reset", "widget-1"],
		["remove", "widget-1"],
		["cleared"],
	]);
});
