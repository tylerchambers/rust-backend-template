const themeKey = "project-desk:theme";
type Theme = "light" | "dark";

function syncStoredTheme(event?: StorageEvent): void {
	if (event && event.key !== themeKey && event.key !== null) return;

	let theme: Theme = "light";
	try {
		const storage = window.localStorage;
		if (event && event.storageArea !== storage) return;
		// Read the latest value even if several tabs changed it in quick succession.
		if (storage.getItem(themeKey) === "dark") theme = "dark";
	} catch {
		// Start in light mode, but keep this tab's choice if storage later fails.
		if (event) return;
	}
	document.documentElement.dataset.theme = theme;
}

export function initializeTheme(): void {
	window.addEventListener("storage", syncStoredTheme);
	syncStoredTheme();
}

export function setTheme(theme: Theme): void {
	document.documentElement.dataset.theme = theme;
	try {
		window.localStorage.setItem(themeKey, theme);
	} catch {
		// Browsers can block persistence; the preference still applies in this tab.
	}
}

export function isDarkMode(): boolean {
	return document.documentElement.dataset.theme === "dark";
}

export function subscribeToTheme(listener: () => void): () => void {
	const observer = new MutationObserver(listener);
	observer.observe(document.documentElement, {
		attributeFilter: ["data-theme"],
	});
	return () => observer.disconnect();
}
