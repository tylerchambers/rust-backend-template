// Docker publishes the integration edge on IPv4; not all system resolvers map
// admin.localhost to loopback. Preserve the virtual host seen by Caddy.
export function edgeFetch(url, init = {}) {
	if (
		url.protocol !== "http:" ||
		(url.hostname !== "localhost" && !url.hostname.endsWith(".localhost"))
	) {
		return fetch(url, init);
	}
	const address = new URL(url);
	address.hostname = "127.0.0.1";
	const headers = new Headers(init.headers);
	headers.set("Host", url.host);
	return fetch(address, { ...init, headers });
}
