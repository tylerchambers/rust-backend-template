import { useQuery } from "@tanstack/react-query";
import { useCallback, useState } from "react";
import {
	type CaptchaAction,
	captchaConfigQuery,
} from "../infrastructure/captcha";
import { AuthenticationError } from "../infrastructure/workspaceResponse";
import { useBackend } from "./backend";

/**
 * CAPTCHA state for one protected form. The form renders `<CaptchaField>`,
 * sends `token` with its request and calls `reset()` after every attempt,
 * successful or not: the server spends a token as soon as it verifies it.
 */
export function useCaptcha(action: CaptchaAction) {
	const config = useQuery(captchaConfigQuery(useBackend()));
	const [token, setToken] = useState<string | null>(null);
	// Incremented to tell the mounted widget to clear itself.
	const [generation, setGeneration] = useState(0);
	const reset = useCallback(() => {
		setToken(null);
		setGeneration((current) => current + 1);
	}, []);
	/** The current token for a submission, or a user-facing error if there is none. */
	const requireToken = useCallback((): string => {
		if (!token)
			throw new AuthenticationError(
				"Complete the verification check before continuing.",
			);
		return token;
	}, [token]);
	return { action, config, token, setToken, generation, reset, requireToken };
}

export type Captcha = ReturnType<typeof useCaptcha>;
