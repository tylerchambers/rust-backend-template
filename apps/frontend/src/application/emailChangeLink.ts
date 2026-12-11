import {
	createContext,
	useContext,
	useEffectEvent,
	useLayoutEffect,
} from "react";

type ReceiveLink = (token: string) => void;
type Subscribe = (receive: ReceiveLink) => () => void;

export const EmailChangeLinks = createContext<Subscribe | null>(null);

// The document owns the fragment until the session check mounts either Account
// settings or Sign in. Never pass the credential through router state.
export function captureEmailChangeLinks(): Subscribe {
	let pending: string | null = null;
	let receiver: ReceiveLink | null = null;

	function deliver(): void {
		if (window.location.pathname !== "/account/settings") pending = null;
		if (pending === null || !receiver) return;
		if ("prerendering" in document && document.prerendering) return;
		const token = pending;
		pending = null;
		receiver(token);
	}

	function capture(): void {
		const { pathname, search, hash } = window.location;
		const prefix = "#email-change=";
		if (pathname !== "/account/settings" || !hash.startsWith(prefix)) return;
		pending = hash.slice(prefix.length);
		window.history.replaceState(window.history.state, "", pathname + search);
		deliver();
	}

	capture();
	// Same-document links can dispatch popstate before hashchange.
	window.addEventListener("popstate", capture);
	window.addEventListener("hashchange", capture);
	document.addEventListener("prerenderingchange", deliver);
	return (receive) => {
		receiver = receive;
		deliver();
		return () => {
			receiver = null;
		};
	};
}

export function useEmailChangeLink(receive: ReceiveLink): void {
	const subscribe = useContext(EmailChangeLinks);
	const onLink = useEffectEvent(receive);
	useLayoutEffect(() => subscribe?.((token) => onLink(token)), [subscribe]);
}
