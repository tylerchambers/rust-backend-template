import { type JSX, useSyncExternalStore } from "react";
import type { ThemePreference } from "../theme";
import { Label } from "./ui/label";

/** The one dark-mode control, bound to an app's stored theme preference. */
export function DarkModeToggle({
	preference,
}: {
	preference: ThemePreference;
}): JSX.Element {
	const darkMode = useSyncExternalStore(
		preference.subscribe,
		preference.isDarkMode,
	);
	return (
		<Label className="min-h-control w-fit cursor-pointer gap-2">
			<input
				type="checkbox"
				className="size-4 cursor-pointer accent-primary"
				checked={darkMode}
				onChange={(event) =>
					preference.set(event.currentTarget.checked ? "dark" : "light")
				}
			/>
			Dark mode
		</Label>
	);
}
