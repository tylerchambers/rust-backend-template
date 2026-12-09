import assert from "node:assert/strict";
import { readFileSync, readlinkSync } from "node:fs";
import { join } from "node:path";

const phase = process.argv[2];
assert.ok(
	phase === "offline" || phase === "online",
	"Expected offline or online",
);
const {
	PUBLIC_ORIGIN,
	PRIVATE_API_ORIGIN,
	FRONTEND_RELEASE_ROOT: root,
} = process.env;
assert.ok(
	PUBLIC_ORIGIN && root,
	"Expected PUBLIC_ORIGIN and FRONTEND_RELEASE_ROOT",
);
const baseline = "frontend-v0.0.1";
const entries = [
	"/",
	"/sign-in",
	"/accept-invitation",
	"/notifications",
	"/account/settings",
	"/organizations",
	"/organizations/example",
];

function request(path, origin = PUBLIC_ORIGIN, method = "GET") {
	return fetch(new URL(path, origin), {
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
	if (new URL(PUBLIC_ORIGIN).protocol === "https:") {
		assert.equal(
			response.headers.get("strict-transport-security"),
			"max-age=31536000",
		);
	} else {
		assert.equal(response.headers.get("strict-transport-security"), null);
	}
}

async function assertShell(html) {
	for (const path of entries) {
		for (const method of ["GET", "HEAD"]) {
			const response = await request(path, PUBLIC_ORIGIN, method);
			assertStatic(response, /^text\/html(?:;|$)/i);
			assert.equal(response.headers.get("cache-control"), "no-cache", path);
			assert.equal(
				response.headers.get("content-security-policy"),
				"default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self'; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; object-src 'none'; frame-ancestors 'none'",
				path,
			);
			assert.equal(await response.text(), method === "HEAD" ? "" : html, path);
		}
	}
}

async function assertAsset({ path, type, bytes }) {
	const response = await request(path);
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

async function assertNotFound(path) {
	const response = await request(path);
	assert.equal(response.status, 404, path);
	assert.doesNotMatch(
		response.headers.get("cache-control") ?? "",
		/immutable|max-age=31536000/i,
		path,
	);
}

assert.equal(readlinkSync(join(root, "current")), `releases/${baseline}`);
const release = join(root, "releases", baseline);
const originalHtml = readFileSync(join(release, "index.html"), "utf8");
await assertShell(originalHtml);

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
	.transform(new Response(originalHtml))
	.text();
assert.ok(
	scripts.length && styles.length,
	"Expected emitted scripts and styles",
);
const originalAssets = [];
for (const path of [...scripts, ...styles]) {
	assert.match(path, /^\/assets\/[\w.-]+$/);
	const type = scripts.includes(path)
		? /^(?:text|application)\/javascript(?:;|$)/i
		: /^text\/css(?:;|$)/i;
	const asset = { path, type, bytes: readFileSync(join(release, path)) };
	await assertAsset(asset);
	originalAssets.push(asset);
}

for (const path of [
	"/assets/absent-12345678.js",
	"/assets/",
	"/unknown",
	"/current/index.html",
	"/.env",
	"/metrics",
	"/metrics/http",
]) {
	await assertNotFound(path);
}
const ready = await request("/ready");
if (phase === "offline") {
	assert.ok(ready.status >= 500, `Unexpected offline /ready: ${ready.status}`);
} else {
	assert.equal(ready.status, 200, "/ready");
	assert.ok(PRIVATE_API_ORIGIN, "Expected PRIVATE_API_ORIGIN");
	for (const path of [
		...entries,
		...originalAssets.map((asset) => asset.path),
	]) {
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
}
