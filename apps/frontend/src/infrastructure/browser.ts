export type WriteHeaders = { Origin: string; "x-csrf-token": string };

export interface SessionNotifier {
	notify(): void;
	subscribe(listener: () => void): () => void;
}

const CSRF_COOKIE_PREFIX = "__Host-csrf=";

export function parseCsrfCookie(cookieHeader: string): string {
	let token: string | undefined;
	for (const part of cookieHeader.split(";")) {
		const trimmed = part.trim();
		if (!trimmed.startsWith(CSRF_COOKIE_PREFIX)) continue;
		if (token !== undefined) return "";
		token = trimmed.slice(CSRF_COOKIE_PREFIX.length);
	}
	return token ?? "";
}

export function csrfToken(): string {
	return parseCsrfCookie(document.cookie);
}

// The browser supplies Origin on the wire; the generated SDK also requires it in the DTO.
export function writeHeaders(): WriteHeaders {
	return { Origin: window.location.origin, "x-csrf-token": csrfToken() };
}

export class BrowserSessionNotifier implements SessionNotifier {
	readonly #channelName: string;
	readonly #sender = crypto.randomUUID();

	constructor(channelName = "project-desk:session") {
		this.#channelName = channelName;
	}

	notify(): void {
		if (typeof BroadcastChannel === "undefined") return;
		const channel = new BroadcastChannel(this.#channelName);
		try {
			channel.postMessage({ sender: this.#sender });
		} finally {
			channel.close();
		}
	}

	subscribe(listener: () => void): () => void {
		if (typeof BroadcastChannel === "undefined") return () => {};
		const channel = new BroadcastChannel(this.#channelName);
		const onMessage = (event: MessageEvent): void => {
			const data: unknown = event.data;
			if (
				typeof data === "object" &&
				data !== null &&
				"sender" in data &&
				data.sender === this.#sender
			) {
				return;
			}
			listener();
		};
		channel.addEventListener("message", onMessage);
		return () => {
			channel.removeEventListener("message", onMessage);
			channel.close();
		};
	}
}
