import { useQuery } from "@tanstack/react-query";
import { useFederation } from "./backend";

/** No proof or account details are persisted; the API resolves the current browser's binding. */
export function usePendingConnection() {
	const api = useFederation();
	return useQuery({
		queryKey: ["federation", "pending"],
		gcTime: 0,
		queryFn: ({ signal }) => api.pending(signal),
	});
}
