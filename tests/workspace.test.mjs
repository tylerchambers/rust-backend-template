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
	"lettre",
	"utoipa",
	"cookie",
	"maxminddb",
	"prometheus-client",
];

const httpAdapterDeps = ["axum", "tower", "tower-http", "utoipa", "cookie"];
const persistenceDeps = ["sqlx", "riverqueue", "redis"];
const apiForbiddenDeps = [...persistenceDeps, "lettre", "reqwest", "maxminddb"];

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
