import { expect, test } from "bun:test";

const layers = {
	domain: [],
	application: ["domain"],
	api: ["domain", "application"],
	infrastructure: ["domain", "application"],
	bootstrap: ["domain", "application", "infrastructure"],
	server: ["bootstrap", "api", "application", "infrastructure", "domain"],
	worker: ["bootstrap", "infrastructure"],
	migrate: [],
};

const coreForbiddenDeps = [
	"axum",
	"tower",
	"tower-http",
	"tokio",
	"reqwest",
	"hyper-util",
	"hyper-rustls",
	"lettre",
	"utoipa",
	"cookie",
	"maxminddb",
	"prometheus-client",
];

const httpAdapterDeps = ["axum", "tower", "tower-http", "utoipa", "cookie"];
const persistenceDeps = ["sqlx", "riverqueue", "redis"];
// Outbound HTTP (CAPTCHA verification) stays in infrastructure adapters.
const apiForbiddenDeps = [
	...persistenceDeps,
	"lettre",
	"reqwest",
	"hyper-util",
	"hyper-rustls",
	"maxminddb",
];

test("workspace crates inherit lint policy and depend only on permitted layers", async () => {
	const { packages } =
		await Bun.$`cargo metadata --no-deps --locked --format-version 1`.json();
	for (const pkg of packages) {
		expect(Object.hasOwn(layers, pkg.name), pkg.name).toBe(true);
		const manifest = Bun.TOML.parse(await Bun.file(pkg.manifest_path).text());
		expect(manifest.lints, pkg.name).toEqual({ workspace: true });
		for (const { name, kind } of pkg.dependencies) {
			if (kind === "dev") continue;
			const edge = `${pkg.name} -> ${name}`;
			if (Object.hasOwn(layers, name))
				expect(layers[pkg.name], edge).toContain(name);
			if (["domain", "application"].includes(pkg.name)) {
				expect(coreForbiddenDeps, edge).not.toContain(name);
				expect(persistenceDeps, edge).not.toContain(name);
			}
			if (pkg.name === "api") {
				expect(apiForbiddenDeps, edge).not.toContain(name);
			}
			if (["infrastructure", "worker", "migrate"].includes(pkg.name)) {
				expect(httpAdapterDeps, edge).not.toContain(name);
			}
		}
	}
});

const jsWorkspaceRules = {
	"packages/ui/package.json": {
		allowedInternal: [],
		forbidden: [
			"rust-backend-template-sdk",
			"frontend",
			"admin",
			"@tanstack/react-router",
			"@tanstack/react-query",
		],
	},
	"sdk/package.json": {
		allowedInternal: [],
		forbidden: ["@repo/ui", "frontend", "admin", "react", "react-dom"],
	},
	"apps/frontend/package.json": {
		allowedInternal: ["@repo/ui", "rust-backend-template-sdk"],
		forbidden: ["admin"],
	},
	"apps/admin/package.json": {
		allowedInternal: ["@repo/ui", "rust-backend-template-sdk"],
		forbidden: ["frontend"],
	},
};

test("JavaScript workspaces depend only on permitted internal and framework packages", async () => {
	const internalNames = new Set([
		"@repo/ui",
		"rust-backend-template-sdk",
		"frontend",
		"admin",
	]);
	for (const [manifestPath, rule] of Object.entries(jsWorkspaceRules)) {
		const manifest = await Bun.file(manifestPath).json();
		const deps = [
			...Object.keys(manifest.dependencies ?? {}),
			...Object.keys(manifest.devDependencies ?? {}),
			...Object.keys(manifest.peerDependencies ?? {}),
			...Object.keys(manifest.optionalDependencies ?? {}),
		];
		for (const dep of deps) {
			const edge = `${manifest.name} -> ${dep}`;
			expect(rule.forbidden, edge).not.toContain(dep);
			if (internalNames.has(dep)) {
				expect(rule.allowedInternal, edge).toContain(dep);
			}
		}
	}
});

// `crates/api/src/transport.rs` owns browser-write transport rules, `cookies.rs`
// owns cookie names, and `openapi.rs` derives their documentation; handlers
// must not restate them.
test("API handlers do not hand-write transport parameters or the default error envelope", async () => {
	const owners = new Set(["transport.rs", "openapi.rs", "cookies.rs"]);
	const restated =
		/"(?:Origin|x-csrf-token)"\s*=\s*String\s*,\s*Header|status\s*=\s*"default"|"__Host-(?:session|operator|csrf)"/;
	for await (const file of new Bun.Glob("crates/api/src/**/*.rs").scan()) {
		if (owners.has(file.split("/").at(-1)) || file.endsWith("/tests.rs"))
			continue;
		const source = await Bun.file(file).text();
		const production = source.split("#[cfg(test)]")[0];
		expect(restated.test(production), file).toBe(false);
	}
});

// The SDK client owns request transport policy (no-store, no redirects, CSRF
// proof) and paging boundaries; app adapters must not restate them per call.
test("browser apps do not restate SDK transport or paging policy", async () => {
	const restated =
		/\bredirect:\s*"|\bcache:\s*"no-store"|x-csrf-token|\.length\s*===\s*API_PAGE_SIZE/;
	for (const app of ["apps/frontend/src", "apps/admin/src"]) {
		for await (const file of new Bun.Glob(`${app}/**/*.{ts,tsx}`).scan()) {
			const source = await Bun.file(file).text();
			expect(restated.test(source), file).toBe(false);
		}
	}
});

// `crates/infrastructure/tests/support` owns test database access: adapters run
// on the RLS-enforced runtime role and the superuser pool is explicit. Only the
// raw RLS tests, which need a single connection that switches roles, connect directly.
test("infrastructure integration tests obtain databases through the shared fixture", async () => {
	const direct =
		/env::var\("(?:TEST_)?DATABASE_URL"\)|Database::new\([^)]*&\[17; 32\]/;
	const exempt = new Set(["rls.rs"]);
	for await (const file of new Bun.Glob(
		"crates/infrastructure/tests/*.rs",
	).scan()) {
		if (exempt.has(file.split("/").at(-1))) continue;
		expect(direct.test(await Bun.file(file).text()), file).toBe(false);
	} // API tests may build adapters only on the runtime role.
	for await (const file of new Bun.Glob("crates/api/tests/*.rs").scan()) {
		const builds =
			(await Bun.file(file).text()).match(/Database::new\(\s*\w+/g) ?? [];
		for (const build of builds) expect(build, file).toMatch(/\(\s*runtime$/);
	}
});

// Browser copy follows one voice: "Sign in/out", "admin" for the organization
// role, "Invitations", no "Please", typographic apostrophes and ellipses, and
// standard request failures only from @repo/ui/lib/messages.
test("browser copy uses one vocabulary and one source for request failures", async () => {
	const { requestMessages } = await import(
		"../packages/ui/src/lib/messages.ts"
	);
	const owner = "packages/ui/src/lib/messages.ts";
	const banned =
		/[A-Za-z]'[a-z]|\.\.\.["`<]|\bPlease\b|\bLog (?:in|out)\b|\bLogged in\b|\bInvites\b|\b[Aa]dministrator\b/;
	for (const pattern of [
		"apps/frontend/src/**/*.{ts,tsx}",
		"apps/admin/src/**/*.{ts,tsx}",
		"packages/ui/src/**/*.{ts,tsx}",
	]) {
		for await (const file of new Bun.Glob(pattern).scan()) {
			const source = await Bun.file(file).text();
			const copy = source
				.split("\n")
				.filter((line) => !/^\s*(?:\/\/|\/?\*)/.test(line))
				.join("\n");
			expect(copy.match(banned)?.[0], file).toBeUndefined();
			if (file === owner) continue;
			for (const message of Object.values(requestMessages))
				expect(source.includes(message), `${file}: ${message}`).toBe(false);
		}
	}
});
