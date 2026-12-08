export const workspacePageSize = 50;

export function nextIdCursor<Row>(
	page: readonly Row[],
	key: keyof Row & string = "id" as keyof Row & string,
): string | undefined {
	const cursor = page.at(-1)?.[key];
	return page.length === workspacePageSize && typeof cursor === "string"
		? cursor
		: undefined;
}
