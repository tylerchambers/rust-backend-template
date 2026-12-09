import { z } from "zod";

export type Member = { userId: string; isAdmin: boolean; email?: string };

export function hasMultipleAdmins(members: readonly Member[]): boolean {
	let firstAdminId: string | undefined;
	for (const member of members) {
		if (!member.isAdmin) continue;
		if (firstAdminId !== undefined && firstAdminId !== member.userId)
			return true;
		firstAdminId = member.userId;
	}
	return false;
}

export function canLeaveOrganization(
	isAdmin: boolean,
	members: readonly Member[],
): boolean {
	return !isAdmin || hasMultipleAdmins(members);
}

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

export type InvitationLink = {
	organizationId: string;
	invitationId: string;
	token: string;
};

const uuidSchema = z.uuid();

export function parseInvitationFragment(
	fragment: string,
): InvitationLink | null {
	const parts = fragment.split(":");
	if (parts.length !== 3) return null;
	const [rawOrg, rawId, token] = parts;
	if (!rawOrg || !rawId || !token || /\s/.test(token)) return null;
	const org = uuidSchema.safeParse(rawOrg.toLowerCase());
	const id = uuidSchema.safeParse(rawId.toLowerCase());
	if (!org.success || !id.success) return null;
	return {
		organizationId: org.data,
		invitationId: id.data,
		token,
	};
}

export function reviewInvitation(
	email: string,
	isAdmin: boolean,
): InvitationReview {
	const recipient = invitationEmail.safeParse(email);
	if (!recipient.success) return { status: "invalid-email" };
	return { status: "ready", draft: { email: recipient.data, isAdmin } };
}
