// The integration stack runs CAPTCHA_PROVIDER=simulated. These helpers pass it
// the way a person would (the checkbox) or the way an API client would (a token).

const PROTECTED = [
	[/^\/v1\/auth\/request$/, "sign_in"],
	[/^\/v1\/me\/email\/request$/, "email_change"],
	[/^\/v1\/organizations\/[^/]+\/invitations$/, "invitation"],
];

/** A fresh single-use token in the format `SimulatedVerifier` accepts. */
export function simulatedCaptchaToken(action) {
	const nonce = crypto.randomUUID().replaceAll("-", "");
	return `sim1.${action}.${Date.now()}.${nonce}`;
}

/** The CAPTCHA header for a protected POST path, or none for any other path. */
export function captchaHeaders(path) {
	const pathname = new URL(path, "http://unused.invalid").pathname;
	const action = PROTECTED.find(([pattern]) => pattern.test(pathname))?.[1];
	return action ? { "x-captcha-token": simulatedCaptchaToken(action) } : {};
}

/** Tick the simulated widget on the current form. */
export async function passCaptcha(page) {
	await page.getByLabel("I’m not a robot").check();
}
