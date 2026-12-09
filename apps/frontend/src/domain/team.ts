import { z } from "zod";

export type Member = { userId: string; isAdmin: boolean; email?: string };

export type InvitationDraft = { email: string; isAdmin: boolean };

export const invitationStatus = z.enum([
	"pending",
	"accepted",
	"revoked",
	"declined",
	"expired",
]);

export type InvitationStatus = z.infer<typeof invitationStatus>;

export function canRevokeInvitation(status: InvitationStatus): boolean {
	return status === "pending";
}

type InvitationReview =
	| { status: "invalid-email" }
	| { status: "ready"; draft: InvitationDraft };

const invitationEmail = z
	.string()
	.trim()
	.max(254)
	.pipe(z.email({ pattern: z.regexes.html5Email }))
	.refine((email) => {
		const local = email.slice(0, email.indexOf("@"));
		return (
			local.length <= 64 &&
			!local.startsWith(".") &&
			!local.endsWith(".") &&
			!local.includes("..")
		);
	}, "Use an unquoted email address without empty parts.")
	.transform((email) => email.toLowerCase());

export function reviewInvitation(
	email: string,
	isAdmin: boolean,
): InvitationReview {
	const recipient = invitationEmail.safeParse(email);
	if (!recipient.success) return { status: "invalid-email" };
	return { status: "ready", draft: { email: recipient.data, isAdmin } };
}
