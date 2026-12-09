import { SettingsSection } from "@repo/ui/components/page-header";
import { Label } from "@repo/ui/components/ui/label";
import { type JSX, useSyncExternalStore } from "react";
import { themePreference } from "../infrastructure/theme";

export function AppearanceSettings(): JSX.Element {
	const darkMode = useSyncExternalStore(
		themePreference.subscribe,
		themePreference.isDarkMode,
	);
	return (
		<SettingsSection
			title="Appearance"
			description="Choose the color scheme for this browser."
		>
			<Label className="min-h-control w-fit cursor-pointer gap-2">
				<input
					type="checkbox"
					className="size-4 cursor-pointer accent-primary"
					checked={darkMode}
					onChange={(event) =>
						themePreference.set(event.currentTarget.checked ? "dark" : "light")
					}
				/>
				Dark mode
			</Label>
		</SettingsSection>
	);
}
