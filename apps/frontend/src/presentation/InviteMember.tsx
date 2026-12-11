import { FormField } from "@repo/ui/components/form-field";
import { FormActions, StackedForm } from "@repo/ui/components/form-layout";
import { PageHeader } from "@repo/ui/components/page-header";
import { Button } from "@repo/ui/components/ui/button";
import { Input } from "@repo/ui/components/ui/input";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@repo/ui/components/ui/select";
import { Link, useNavigate } from "@tanstack/react-router";
import { type JSX, useEffect, useId, useState } from "react";
import { useCaptcha } from "../application/captcha";
import { useInvitationManagement } from "../application/teamManagement";
import { type InvitationDraft, reviewInvitation } from "../domain/team";
import { roleLabel } from "../domain/workspace";
import { CaptchaField } from "./CaptchaField";
import { ConfirmAction } from "./ConfirmAction";

export function InviteMember({
	organizationId,
}: {
	organizationId: string;
}): JSX.Element {
	const navigate = useNavigate();
	const { invite } = useInvitationManagement(organizationId);
	const captcha = useCaptcha("invitation");
	const emailId = useId();
	const roleId = useId();
	const [email, setEmail] = useState("");
	const [isAdmin, setIsAdmin] = useState(false);
	const [draft, setDraft] = useState<InvitationDraft | null>(null);
	const [sent, setSent] = useState(false);
	const review = reviewInvitation(email, isAdmin);
	const emailError =
		email && review.status === "invalid-email"
			? "Enter a valid email address."
			: undefined;

	useEffect(() => {
		if (sent) {
			void navigate({
				to: "/organizations/$organizationId/settings",
				params: { organizationId },
				replace: true,
			});
		}
	}, [sent, navigate, organizationId]);

	return (
		<>
			<StackedForm
				aria-label="Invite member"
				onSubmit={(event) => {
					event.preventDefault();
					if (!draft && !sent && review.status === "ready")
						setDraft(review.draft);
				}}
			>
				<PageHeader
					title="Invite member"
					description="Send an email invitation to join this organization."
				/>
				<FormField
					id={emailId}
					label="Recipient email"
					required
					error={emailError}
				>
					<Input
						id={emailId}
						type="email"
						required
						maxLength={254}
						autoCapitalize="none"
						spellCheck={false}
						placeholder="member@example.com"
						value={email}
						aria-invalid={Boolean(emailError) || undefined}
						aria-describedby={emailError ? `${emailId}-error` : undefined}
						onChange={(event) => setEmail(event.currentTarget.value)}
					/>
				</FormField>
				<FormField id={roleId} label="Invitation role">
					<Select
						value={isAdmin ? "admin" : "member"}
						onValueChange={(value) => setIsAdmin(value === "admin")}
					>
						<SelectTrigger id={roleId}>
							<SelectValue />
						</SelectTrigger>
						<SelectContent>
							<SelectItem value="member">Member</SelectItem>
							<SelectItem value="admin">Admin</SelectItem>
						</SelectContent>
					</Select>
				</FormField>
				<CaptchaField captcha={captcha} disabled={Boolean(draft) || sent} />
				<FormActions>
					<Button
						type="submit"
						disabled={sent || review.status !== "ready" || !captcha.token}
					>
						Review invitation
					</Button>
					<Button asChild variant="outline">
						<Link
							to="/organizations/$organizationId/settings"
							params={{ organizationId }}
						>
							Cancel
						</Link>
					</Button>
				</FormActions>
			</StackedForm>
			{draft && !sent && (
				<ConfirmAction
					label="Send invitation"
					description={`Invite ${draft.email} as ${roleLabel(draft.isAdmin)}?`}
					submit={async () => {
						// Read the token at confirmation: it may have expired during review.
						const token = captcha.requireToken();
						try {
							await invite(draft, token);
						} finally {
							// The server spends the token whatever the outcome.
							captcha.reset();
						}
					}}
					onCancel={() => setDraft(null)}
					onSuccess={() => setSent(true)}
				/>
			)}
		</>
	);
}
