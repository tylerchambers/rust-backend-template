import { type JSX, useId, useSyncExternalStore } from "react";
import { Label } from "../components/ui/label";
import {
	isDarkMode,
	setTheme,
	subscribeToTheme,
} from "../infrastructure/theme";
import { SectionHeader } from "./shared/PageHeader";

export function AppearanceSettings(): JSX.Element {
	const headingId = useId();
	const darkMode = useSyncExternalStore(subscribeToTheme, isDarkMode);
	return (
		<section aria-labelledby={headingId} className="space-y-4">
			<SectionHeader
				id={headingId}
				title="Appearance"
				description="Choose the color scheme for this browser."
			/>
			<Label className="min-h-control w-fit cursor-pointer gap-2">
				<input
					type="checkbox"
					className="size-4 cursor-pointer accent-primary"
					checked={darkMode}
					onChange={(event) =>
						setTheme(event.currentTarget.checked ? "dark" : "light")
					}
				/>
				Dark mode
			</Label>
		</section>
	);
}
