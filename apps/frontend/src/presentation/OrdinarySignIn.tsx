import type { JSX } from "react";
export function OrdinarySignIn(): JSX.Element {
	return (
		<p>
			Using a work-only session?{" "}
			<a className="text-link" href="/?federation=account">
				Sign in to your ordinary account
			</a>{" "}
			to manage your account or other organizations.
		</p>
	);
}
