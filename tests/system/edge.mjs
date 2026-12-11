import assert from "node:assert/strict";
import { readFileSync, readlinkSync } from "node:fs";
import { join } from "node:path";
import { edgeFetch } from "./edge-fetch.mjs";

const phase = process.argv[2];
assert.ok(
	phase === "offline" || phase === "online",
	"Expected offline or online",
);
const {
	PUBLIC_ORIGIN,
	ADMIN_ORIGIN,
	PRIVATE_API_ORIGIN,
	FRONTEND_RELEASE_ROOT: root,
} = process.env;
assert.ok(
	PUBLIC_ORIGIN && ADMIN_ORIGIN && root,
	"Expected PUBLIC_ORIGIN, ADMIN_ORIGIN and FRONTEND_RELEASE_ROOT",
);
const entries = [
	"/",
	"/sign-in",
	"/invites",
	"/notifications",
	"/account/settings",
	"/organizations",
	"/organizations/example",
];
const adminEntries = [
	"/",
	"/accounts",
	"/accounts/example",
	"/organizations",
	"/organizations/example",
	"/projects",
	"/invitations",
	"/operators",
	"/audit-log",
];

function request(path, origin = PUBLIC_ORIGIN, method = "GET") {
	return edgeFetch(new URL(path, origin), {
		method,
		redirect: "manual",
		signal: AbortSignal.timeout(5000),
	});
}

function assertStatic(response, type) {
	assert.equal(response.status, 200, response.url);
	assert.match(response.headers.get("content-type") ?? "", type, response.url);
	assert.equal(response.headers.get("referrer-policy"), "no-referrer");
	assert.equal(response.headers.get("x-content-type-options"), "nosniff");
	assert.equal(response.headers.get("x-frame-options"), "DENY");
	assert.equal(response.headers.get("set-cookie"), null, response.url);
	if (new URL(response.url).protocol === "https:") {
		assert.equal(
			response.headers.get("strict-transport-security"),
			"max-age=31536000",
		);
	} else {
		assert.equal(response.headers.get("strict-transport-security"), null);
	}
}

async function assertShell(html, routes, origin) {
	for (const path of routes) {
		for (const method of ["GET", "HEAD"]) {
			const response = await request(path, origin, method);
			assertStatic(response, /^text\/html(?:;|$)/i);
			assert.equal(response.headers.get("cache-control"), "no-cache", path);
			assert.equal(
				response.headers.get("content-security-policy"),
				// Integration runs the simulated CAPTCHA, so CAPTCHA_CSP_SOURCES is empty on both sites.
				"default-src 'none'; script-src 'self' ; style-src 'self' 'unsafe-inline' ; img-src 'self'; font-src 'self'; connect-src 'self' ; frame-src 'self' ; base-uri 'none'; form-action 'none'; object-src 'none'; frame-ancestors 'none'",
				path,
			);
			assert.equal(await response.text(), method === "HEAD" ? "" : html, path);
		}
	}
}

async function assertAsset({ path, type, bytes }, origin) {
	const response = await request(path, origin);
	assertStatic(response, type);
	assert.equal(
		response.headers.get("content-security-policy"),
		"default-src 'none'; frame-ancestors 'none'",
		path,
	);
	const cache = response.headers.get("cache-control")?.split(/,\s*/);
	assert.ok(
		cache?.includes("immutable") && cache.includes("max-age=31536000"),
		path,
	);
	assert.ok(bytes.length > 0, path);
	assert.ok(
		bytes.equals(Buffer.from(await response.arrayBuffer())),
		`Wrong asset bytes at ${path}`,
	);
}

async function assertNotFound(path, origin) {
	const response = await request(path, origin);
	assert.equal(response.status, 404, `${origin}${path}`);
	assert.doesNotMatch(
		response.headers.get("cache-control") ?? "",
		/immutable|max-age=31536000/i,
		path,
	);
}

async function assertBundle(component, directory, routes, origin) {
	const baseline = `releases/${component}-v0.0.1`;
	assert.equal(readlinkSync(join(directory, "current")), baseline);
	const release = join(directory, baseline);
	const html = readFileSync(join(release, "index.html"), "utf8");
	await assertShell(html, routes, origin);

	const scripts = [];
	const styles = [];
	await new HTMLRewriter()
		.on("script[src]", {
			element: (el) => {
				scripts.push(el.getAttribute("src"));
			},
		})
		.on('link[rel="stylesheet"]', {
			element: (el) => {
				styles.push(el.getAttribute("href"));
			},
		})
		.transform(new Response(html))
		.text();
	assert.ok(scripts.length && styles.length, `Missing ${component} assets`);
	const paths = [...scripts, ...styles];
	for (const path of paths) {
		assert.ok(path.startsWith("/assets/"), path);
		const filename = path.slice("/assets/".length);
		assert.match(filename, /^[\w.-]+$/);
		const type = scripts.includes(path)
			? /^(?:text|application)\/javascript(?:;|$)/i
			: /^text\/css(?:;|$)/i;
		await assertAsset(
			{ path, type, bytes: readFileSync(join(release, "assets", filename)) },
			origin,
		);
	}
	return paths;
}

const assets = await assertBundle("frontend", root, entries, PUBLIC_ORIGIN);
const adminAssets = await assertBundle(
	"admin",
	join(root, "admin"),
	adminEntries,
	ADMIN_ORIGIN,
);

for (const origin of [PUBLIC_ORIGIN, ADMIN_ORIGIN]) {
	for (const path of [
		"/assets/absent-12345678.js",
		"/assets/",
		"/admin",
		"/admin/",
		"/admin/accounts",
		`/admin${adminAssets[0]}`,
		"/admin/current/index.html",
		"/unknown",
		"/current/index.html",
		"/.env",
		"/metrics",
		"/metrics/http",
	]) {
		await assertNotFound(path, origin);
	}
}

for (const path of [
	"/operators",
	"/accounts/example",
	"/v1/admin",
	"/v1/admin/me",
	"/v1/admin/auth/csrf",
]) {
	await assertNotFound(path, PUBLIC_ORIGIN);
}
for (const path of [
	"/sign-in",
	"/account/settings",
	"/v1/me",
	"/v1/auth/csrf",
	"/health",
	"/ready",
	"/openapi.json",
]) {
	await assertNotFound(path, ADMIN_ORIGIN);
}

for (const [origin, own, other] of [
	[PUBLIC_ORIGIN, assets, adminAssets],
	[ADMIN_ORIGIN, adminAssets, assets],
]) {
	const foreignAssets = other.filter((path) => !own.includes(path));
	assert.ok(foreignAssets.length, "Expected a distinct bundle per app");
	for (const path of foreignAssets) {
		await assertNotFound(path, origin);
	}
}
const unknown = new URL(PUBLIC_ORIGIN);
unknown.hostname = "unknown.localhost";
for (const path of ["/", assets[0], adminAssets[0], "/v1/me", "/v1/admin/me"]) {
	await assertNotFound(path, unknown.origin);
}
const ready = await request("/ready");
if (phase === "offline") {
	assert.ok(ready.status >= 500, `Unexpected offline /ready: ${ready.status}`);
} else {
	assert.equal(ready.status, 200, "/ready");
	assert.ok(PRIVATE_API_ORIGIN, "Expected PRIVATE_API_ORIGIN");
	const staticPaths = new Set([
		...entries,
		...adminEntries,
		...assets,
		...adminAssets,
	]);
	for (const path of staticPaths) {
		assert.equal(
			(await request(path, PRIVATE_API_ORIGIN)).status,
			404,
			`private ${path}`,
		);
	}
	for (const origin of [PUBLIC_ORIGIN, PRIVATE_API_ORIGIN]) {
		const me = await request("/v1/me", origin);
		assert.equal(me.status, 401, me.url);
		assert.match(
			me.headers.get("content-type") ?? "",
			/^application\/json(?:;|$)/i,
		);
		assert.deepEqual(await me.json(), { code: "unauthenticated" });
	}
	for (const origin of [ADMIN_ORIGIN, PRIVATE_API_ORIGIN]) {
		const operator = await request("/v1/admin/me", origin);
		assert.equal(operator.status, 401, operator.url);
	}
}
