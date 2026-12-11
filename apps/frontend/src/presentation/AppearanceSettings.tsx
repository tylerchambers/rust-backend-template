import { DarkModeToggle } from "@repo/ui/components/dark-mode-toggle";
import { SettingsSection } from "@repo/ui/components/page-header";
import type { JSX } from "react";
import { themePreference } from "../infrastructure/theme";

export function AppearanceSettings(): JSX.Element {
	return (
		<SettingsSection
			title="Appearance"
			description="Choose the color scheme for this browser."
		>
			<DarkModeToggle preference={themePreference} />
		</SettingsSection>
	);
}
