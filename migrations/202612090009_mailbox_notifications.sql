ALTER TABLE notifications
    DROP CONSTRAINT notifications_kind_check,
    DROP CONSTRAINT notifications_audience_check,
    DROP CONSTRAINT notifications_check,
    ADD CHECK (kind IN ('project.created', 'invitation.accepted', 'invitation.received')),
    ADD CHECK (audience IN ('organization', 'user', 'mailbox')),
    ADD CHECK ((audience = 'user') = (recipient_user_id IS NOT NULL)),
    ADD CHECK ((audience = 'mailbox') = (kind = 'invitation.received')),
    ADD CHECK (audience <> 'mailbox' OR id = subject_id);

-- A mailbox offer has a stable notification identity even before its recipient
-- has a user ID. It uses the same ordering and per-user state as other events.
CREATE FUNCTION notify_invitation_recipient() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
    INSERT INTO public.notifications(id, organization_id, kind, audience, actor_id,
                                     subject_id, payload, dedupe_key)
    SELECT NEW.id, NEW.organization_id, 'invitation.received', 'mailbox', u.id,
           NEW.id, jsonb_build_object('inviter_name', coalesce(u.email, 'A former administrator')),
           'invitation.received:' || NEW.id || ':mailbox'
    FROM public.users u WHERE u.id = NEW.invited_by_user_id;
    RETURN NEW;
END $$;
CREATE TRIGGER invitation_notice AFTER INSERT ON invitations
    FOR EACH ROW EXECUTE FUNCTION notify_invitation_recipient();
REVOKE ALL ON FUNCTION notify_invitation_recipient() FROM PUBLIC;

INSERT INTO notifications(id, organization_id, kind, audience, actor_id,
                          subject_id, payload, dedupe_key, occurred_at)
SELECT i.id, i.organization_id, 'invitation.received', 'mailbox', u.id, i.id,
       jsonb_build_object('inviter_name', coalesce(u.email, 'A former administrator')),
       'invitation.received:' || i.id || ':mailbox',
       coalesce((SELECT min(a.occurred_at) FROM audit_events a WHERE a.organization_id = i.organization_id
                 AND a.action = 'invitation.created' AND a.subject = i.id), i.expires_at - interval '24 hours')
FROM invitations i JOIN users u ON u.id = i.invited_by_user_id
WHERE i.accepted_at IS NULL AND i.declined_at IS NULL AND i.revoked_at IS NULL
    AND i.expires_at > clock_timestamp();

-- Membership never grants access to someone else's invitation. Both inboxes
-- resolve the offer against the verified mailbox and the current tenant state.
CREATE VIEW pending_mailbox_invitations WITH (security_invoker = true) AS
SELECT i.id, i.organization_id, o.name AS organization_name, i.invited_by_user_id,
       i.is_admin, i.expires_at
FROM invitations i JOIN organizations o ON o.id = i.organization_id AND NOT o.archived
WHERE i.email = nullif(current_setting('app.invitation_recipient', true), '')
    AND i.accepted_at IS NULL AND i.declined_at IS NULL AND i.revoked_at IS NULL
    AND i.expires_at > clock_timestamp();
GRANT SELECT ON pending_mailbox_invitations TO template_app;

CREATE POLICY mailbox_inbox ON notifications FOR SELECT USING (
    audience = 'mailbox' AND EXISTS (
        SELECT 1 FROM pending_mailbox_invitations i
        WHERE i.id = notifications.subject_id AND i.organization_id = notifications.organization_id
    )
);

CREATE INDEX notifications_organization_inbox
    ON notifications(organization_id, occurred_at DESC, id DESC) WHERE audience = 'organization';
CREATE VIEW account_notifications WITH (security_invoker = true) AS
SELECT n.*, o.name AS organization_name
FROM notifications n
LEFT JOIN memberships m ON m.organization_id = n.organization_id AND m.user_id = n.recipient_user_id
LEFT JOIN organizations o ON o.id = m.organization_id AND NOT o.archived
WHERE n.audience = 'user' AND n.recipient_user_id =
    nullif(current_setting('app.notification_user_id', true), '')::uuid
UNION ALL
SELECT n.*, o.name AS organization_name
FROM memberships m JOIN organizations o ON o.id = m.organization_id AND NOT o.archived
JOIN notifications n ON n.organization_id = m.organization_id AND n.audience = 'organization'
WHERE m.user_id = nullif(current_setting('app.notification_user_id', true), '')::uuid
UNION ALL
SELECT n.*, i.organization_name
FROM pending_mailbox_invitations i
JOIN notifications n ON n.id = i.id AND n.organization_id = i.organization_id AND n.audience = 'mailbox';
GRANT SELECT ON account_notifications TO template_app;
