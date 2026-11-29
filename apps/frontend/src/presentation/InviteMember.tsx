import { Link, useNavigate } from "@tanstack/react-router";
import { type JSX, useEffect, useId, useState } from "react";
import { useInvitationManagement } from "../application/teamManagement";
import { Button } from "../components/ui/button";
import {
	Card,
	CardContent,
	CardDescription,
	CardHeader,
	CardTitle,
} from "../components/ui/card";
import { Input } from "../components/ui/input";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "../components/ui/select";
import { type InvitationDraft, reviewInvitation } from "../domain/team";
import { roleLabel } from "../domain/workspace";
import { ConfirmAction } from "./ConfirmAction";
import { FormField } from "./shared/FormField";

export function InviteMember({
	organizationId,
}: {
	organizationId: string;
}): JSX.Element {
	const navigate = useNavigate();
	const { invite } = useInvitationManagement(organizationId);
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
			<Card className="max-w-lg">
				<CardHeader>
					<CardTitle>
						<h1 className="text-xl font-semibold tracking-tight">
							Invite member
						</h1>
					</CardTitle>
					<CardDescription>
						Send an email invitation to join this organization.
					</CardDescription>
				</CardHeader>
				<CardContent>
					<form
						className="space-y-4"
						aria-label="Invite member"
						onSubmit={(event) => {
							event.preventDefault();
							if (!draft && !sent && review.status === "ready")
								setDraft(review.draft);
						}}
					>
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
						<div className="flex flex-wrap items-center gap-2 pt-1">
							<Button
								type="submit"
								disabled={sent || review.status !== "ready"}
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
						</div>
					</form>
				</CardContent>
			</Card>
			{draft && !sent && (
				<ConfirmAction
					label="Send invitation"
					description={`Invite ${draft.email} as ${roleLabel(draft.isAdmin)}?`}
					submit={() => invite(draft)}
					onCancel={() => setDraft(null)}
					onSuccess={() => setSent(true)}
				/>
			)}
		</>
	);
}
