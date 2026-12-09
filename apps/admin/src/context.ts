import { createContext, useContext } from "react";
import type { AdminApi } from "./api";

export const ApiContext = createContext<AdminApi | null>(null);
export function useAdminApi(): AdminApi {
	const api = useContext(ApiContext);
	if (!api) throw new Error("Missing administration service");
	return api;
}
