ALTER TABLE organizations ADD COLUMN archived boolean NOT NULL DEFAULT false;
REVOKE DELETE ON organizations FROM template_app;

-- A delivery job that runs while archived is resumed on restore, provided its
-- invitation is still pending. Do not rotate an already delivered token.
ALTER TABLE invitations ADD COLUMN delivery_deferred boolean NOT NULL DEFAULT false;

-- Recipient discovery must not expose an archived workspace name. Leave the
-- separate mailbox policy on invitations intact: releasing an email address
-- must revoke its pending grants even when their workspace is archived.
ALTER POLICY recipient_inbox ON organizations USING (
    NOT archived AND EXISTS (
        SELECT 1 FROM invitations i WHERE i.organization_id = organizations.id
            AND i.email = nullif(current_setting('app.invitation_recipient', true), '')
            AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.declined_at IS NULL
            AND i.expires_at > clock_timestamp()
    )
);

-- Historical events remain writable for lifecycle/account maintenance but an
-- archived workspace cannot be used to read the audit stream.
CREATE POLICY active_audit_reader ON audit_events AS RESTRICTIVE FOR SELECT USING (
    EXISTS (SELECT 1 FROM organizations o WHERE o.id = audit_events.organization_id AND NOT o.archived)
);

-- Broadcasts follow active workspace access. Private notifications belong to
-- their recipient regardless of whether they are still a member.
CREATE POLICY active_broadcast ON notifications AS RESTRICTIVE FOR SELECT USING (
    audience = 'user' OR EXISTS (
        SELECT 1 FROM organizations o WHERE o.id = notifications.organization_id AND NOT o.archived
    )
);
