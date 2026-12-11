type Theme = "light" | "dark";

export type ThemePreference = {
	initialize: () => void;
	set: (theme: Theme) => void;
	isDarkMode: () => boolean;
	subscribe: (listener: () => void) => () => void;
};

export function createThemePreference(storageKey: string): ThemePreference {
	function syncStoredTheme(event?: StorageEvent): void {
		if (event && event.key !== storageKey && event.key !== null) return;

		let theme: Theme = "light";
		try {
			const storage = window.localStorage;
			if (event && event.storageArea !== storage) return;
			// Other tabs may have written again since this event was queued.
			if (storage.getItem(storageKey) === "dark") theme = "dark";
		} catch {
			// Start light if storage is unavailable; retain in-tab changes thereafter.
			if (event) return;
		}
		document.documentElement.dataset.theme = theme;
	}

	return {
		initialize() {
			window.addEventListener("storage", syncStoredTheme);
			syncStoredTheme();
		},
		set(theme) {
			document.documentElement.dataset.theme = theme;
			try {
				window.localStorage.setItem(storageKey, theme);
			} catch {
				// Blocked storage doesn't prevent a theme change in this tab.
			}
		},
		isDarkMode: () => document.documentElement.dataset.theme === "dark",
		subscribe(listener) {
			const observer = new MutationObserver(listener);
			observer.observe(document.documentElement, {
				attributeFilter: ["data-theme"],
			});
			return () => observer.disconnect();
		},
	};
}
