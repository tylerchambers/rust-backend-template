import openapiTS, { astToString } from "openapi-typescript";

/**
 * Header parameters the SDK client supplies on every protected write (see
 * `createTypedClient` in `src/index.ts`). They remain in `openapi.json` for
 * third-party clients but are removed from the generated call signatures so
 * callers never thread transport proof through feature code.
 */
const CLIENT_SUPPLIED_HEADERS = new Set(["origin", "x-csrf-token"]);

const METHODS = [
	"get",
	"put",
	"post",
	"delete",
	"options",
	"head",
	"patch",
	"trace",
];

type Parameter = { in?: string; name?: string };
type Operation = { parameters?: Parameter[] };

const contract = await Bun.file(Bun.argv[2]).json();
for (const item of Object.values<Record<string, Operation>>(contract.paths)) {
	for (const method of METHODS) {
		const operation = item[method];
		if (!operation) continue;
		operation.parameters = operation.parameters?.filter(
			(parameter) =>
				parameter.in !== "header" ||
				!CLIENT_SUPPLIED_HEADERS.has(parameter.name?.toLowerCase() ?? ""),
		);
	}
}
const schema = await openapiTS(contract);
await Bun.write(Bun.argv[3], astToString(schema));
