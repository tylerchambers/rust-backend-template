import { watch } from "node:fs";
import { rename, rm } from "node:fs/promises";
import path from "node:path";
import tailwind from "bun-plugin-tailwind";

const root = process.cwd();
const dist = path.join(root, "dist");
const assets = path.join(dist, "assets");
const entrypoint = path.join(root, "index.html");
const production = process.argv.includes("--production");
const watching = process.argv.includes("--watch");

async function buildOnce(): Promise<boolean> {
	if (production) {
		await rm(dist, { recursive: true, force: true });
	}
	const result = await Bun.build({
		entrypoints: [entrypoint],
		outdir: assets,
		target: "browser",
		publicPath: "/assets/",
		minify: production,
		define: {
			"process.env.NODE_ENV": JSON.stringify(
				production ? "production" : "development",
			),
		},
		plugins: [tailwind],
	});
	if (!result.success) {
		for (const log of result.logs) {
			console.error(log);
		}
		return false;
	}
	await rename(path.join(assets, "index.html"), path.join(dist, "index.html"));
	return true;
}

const ok = await buildOnce();
if (!ok && !watching) {
	process.exit(1);
}

if (watching) {
	let timer: ReturnType<typeof setTimeout> | undefined;
	const scheduleBuild = (): void => {
		if (timer) clearTimeout(timer);
		timer = setTimeout(() => {
			void buildOnce();
		}, 100);
	};
	watch(path.join(root, "src"), { recursive: true }, scheduleBuild);
	watch(
		path.dirname(Bun.resolveSync("@repo/ui/styles.css", root)),
		{ recursive: true },
		scheduleBuild,
	);
	watch(entrypoint, scheduleBuild);
}
