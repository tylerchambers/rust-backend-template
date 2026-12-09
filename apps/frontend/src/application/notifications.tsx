import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
	dismissNotification,
	notificationPrefix,
} from "../infrastructure/notifications";
import { useBackend } from "./backend";

export function useDismissNotification() {
	const client = useBackend();
	const cache = useQueryClient();

	return useMutation({
		mutationFn: (id: string) => dismissNotification(client, id),
		onSettled: () => cache.invalidateQueries({ queryKey: notificationPrefix }),
	});
}
