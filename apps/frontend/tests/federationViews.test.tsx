import { expect, test } from "bun:test";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { BackendContext } from "../src/application/backend";
import { createWorkspaceServices } from "../src/infrastructure/workspaceClient";
import { PendingSignIn, SignIn } from "../src/presentation/SignIn";
import {
	PendingConnection,
	SignInMethods,
} from "../src/presentation/SignInMethods";
import { WorkPolicy } from "../src/presentation/WorkPolicy";
import { WorkEntry } from "../src/presentation/WorkSso";

function view(children: ReactNode, entries: [readonly unknown[], unknown][]) {
	const cache = new QueryClient();
	for (const [key, data] of entries) cache.setQueryData(key, data);
	const backend = createWorkspaceServices({
		baseUrl: "https://desk.test",
		onUnauthenticated: () => {},
	});
	return renderToStaticMarkup(
		<QueryClientProvider client={cache}>
			<BackendContext.Provider value={backend}>
				{children}
			</BackendContext.Provider>
		</QueryClientProvider>,
	);
}
test("configured labels render alongside email without any provider-specific controls", () => {
	const markup = view(<SignIn checking={false} />, [
		[["federation", "public"], [{ id: "new-issuer", label: "Example Corp" }]],
	]);
	expect(markup).toContain("Send sign-in email");
	expect(markup).toContain("Continue with Example Corp");
	expect(
		view(<SignIn checking={false} />, [[["federation", "public"], []]]),
	).not.toContain("Continue with");
});
test("pending first use asks for the local mailbox instead of starting another provider", () => {
	const html = view(<SignIn checking={false} mode="pending" />, [
		[["federation", "public"], [{ id: "new-issuer", label: "Example Corp" }]],
	]);
	expect(html).toContain("Verify your mailbox");
	expect(html).not.toContain("Continue with Example Corp");
});
test("settings distinguish verified mailbox, linked identities and available providers", () => {
	const html = view(<SignInMethods />, [
		[
			["federation", "public"],
			[
				{ id: "a", label: "Provider A" },
				{ id: "b", label: "Provider B" },
			],
		],
		[
			["federation", "methods"],
			{
				email: "local@example.test",
				linked: [{ id: "a", label: "Provider A" }],
			},
		],
	]);
	expect(html).toContain("local@example.test");
	expect(html).toContain("Disconnect Provider A");
	expect(html).toContain("Connect Provider B");
	expect(html).not.toContain("Connect Provider A");
});
test("explicit confirmation shows local mailbox, provider and external account label", () => {
	const html = view(<PendingConnection email="local@example.test" />, [
		[
			["federation", "pending"],
			{
				connection: { id: "a", label: "Provider A" },
				account_label: "external-account",
			},
		],
	]);
	for (const text of [
		"local@example.test",
		"Provider A",
		"external-account",
		"Confirm connection",
	])
		expect(html).toContain(text);
});
test("signed-out work entry offers the required issuer, never public or replacement candidates", () => {
	const id = "143ca191-b6b9-4b14-93f0-9e92f0b29a7d";
	const html = view(<WorkEntry organizationId={id} />, [
		[
			["federation", "organization", id],
			{
				required: "work",
				connections: [
					{ id: "work", label: "Acme" },
					{ id: "next", label: "Replacement" },
				],
			},
		],
	]);
	expect(html).toContain("Sign in with work SSO: Acme");
	expect(html).not.toContain("Replacement");
});
test("organization settings separate testing from requiring and replacing a connection", () => {
	const org = { id: "143ca191-b6b9-4b14-93f0-9e92f0b29a7d", name: "Acme" };
	const html = view(
		<WorkPolicy organization={org} email="admin@example.test" />,
		[
			[
				["federation", "organization", org.id],
				{
					required: "old",
					connections: [
						{ id: "old", label: "Old issuer" },
						{ id: "new", label: "New issuer" },
					],
				},
			],
		],
	);
	for (const text of [
		"Old issuer",
		"Test New issuer",
		"Require New issuer",
		"Disable work SSO",
	])
		expect(html).toContain(text);
	expect(html).not.toContain("Require Old issuer");
});
test("the protected workspace explains how to unlock or enroll without offering public login", () => {
	const id = "143ca191-b6b9-4b14-93f0-9e92f0b29a7d";
	const html = view(
		<WorkEntry organizationId={id} requiredOnly email="member@example.test" />,
		[
			[
				["federation", "organization", id],
				{
					required: "work",
					connections: [{ id: "work", label: "Work provider" }],
				},
			],
		],
	);
	expect(html).toContain("Unlock with Work provider");
	expect(html).toContain("Enroll with Work provider");
	expect(html).not.toContain("Continue with");
});
test("ordinary-account step-up offers email, not a conflicting provider sign-in", () => {
	const html = view(<SignIn checking={false} mode="account" />, [
		[["federation", "public"], [{ id: "g", label: "External" }]],
	]);
	expect(html).toContain("Sign in to your ordinary account");
	expect(html).not.toContain("Continue with External");
});
test("an expired pending link offers email login without asking for another provider proof", () => {
	const html = view(<PendingSignIn checking={false} />, [
		[["federation", "pending"], null],
	]);
	expect(html).toContain("Sign-in connection expired");
	expect(html).toContain("Continue with email sign-in");
	expect(html).not.toContain("Send sign-in email");
});
