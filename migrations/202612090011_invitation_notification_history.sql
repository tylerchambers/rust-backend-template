-- The original mailbox event becomes a private, dismissed account event. Its
-- ID, sender snapshot and position in the inbox do not change.
ALTER TABLE notifications
    DROP CONSTRAINT notifications_check1,
    DROP CONSTRAINT notifications_check2,
    ADD CONSTRAINT invitation_notification_audience CHECK (
        CASE WHEN kind = 'invitation.received' THEN id = subject_id AND (
            (audience = 'mailbox' AND NOT payload ? 'outcome') OR
            (audience = 'user' AND payload ?& ARRAY['outcome', 'organization_name']
                AND (payload->>'outcome' IN ('accepted', 'declined')) IS TRUE
                AND (length(payload->>'organization_name') > 0) IS TRUE)
        ) ELSE audience <> 'mailbox' END
    );

-- Only a still-pending mailbox offer in the selected tenant can be
-- claimed; membership or tenant scope alone cannot read or rewrite a notice.
CREATE POLICY claim_mailbox_offer ON notifications FOR UPDATE USING (
    audience = 'mailbox'
    AND organization_id = nullif(current_setting('app.organization_id', true), '')::uuid
    AND EXISTS (SELECT FROM pending_mailbox_invitations i
                WHERE i.id = notifications.id AND i.organization_id = notifications.organization_id)
) WITH CHECK (
    kind = 'invitation.received' AND audience = 'user'
    AND organization_id = nullif(current_setting('app.organization_id', true), '')::uuid
    AND recipient_user_id = nullif(current_setting('app.notification_user_id', true), '')::uuid
    AND EXISTS (SELECT FROM users u WHERE u.id = notifications.recipient_user_id AND NOT u.disabled
                AND u.email = nullif(current_setting('app.invitation_recipient', true), ''))
);
GRANT UPDATE (audience, recipient_user_id, payload) ON notifications TO template_app;

-- Recover old decisions only from an unambiguous, matching audit actor, never
-- from today's mailbox owner. A later organization rename must not disclose a
-- new private name. Before mailbox notices existed there is no sender snapshot.
WITH proven AS (
    SELECT i.id, i.organization_id, i.invited_by_user_id, a.actor_id,
           CASE WHEN i.accepted_at IS NOT NULL THEN 'accepted' ELSE 'declined' END AS outcome,
           coalesce(i.accepted_at, i.declined_at) AS decided_at
    FROM invitations i JOIN audit_events a ON a.organization_id = i.organization_id AND a.subject = i.id
    WHERE ((a.action = 'invitation.accepted' AND i.accepted_at IS NOT NULL)
        OR (a.action = 'invitation.declined' AND i.declined_at IS NOT NULL))
        AND NOT EXISTS (
            SELECT FROM audit_events other WHERE other.organization_id = a.organization_id
                AND other.subject = a.subject AND other.action IN ('invitation.accepted', 'invitation.declined')
                AND (other.action, other.actor_id) <> (a.action, a.actor_id)
        )
), restored AS (
    INSERT INTO notifications(id, organization_id, kind, audience, recipient_user_id, actor_id,
                              subject_id, payload, dedupe_key, occurred_at)
    SELECT DISTINCT ON (p.id) p.id, p.organization_id, 'invitation.received', 'user', p.actor_id,
           p.invited_by_user_id, p.id, jsonb_build_object('inviter_name', 'An administrator',
               'outcome', p.outcome, 'organization_name', CASE WHEN EXISTS (
                   SELECT FROM audit_events r WHERE r.organization_id = o.id
                   AND r.action = 'organization.renamed' AND r.occurred_at >= p.decided_at
               ) THEN 'an organization' ELSE o.name END),
           'invitation.received:' || p.id || ':mailbox',
           coalesce((SELECT min(c.occurred_at) FROM audit_events c WHERE c.organization_id = o.id
                     AND c.action = 'invitation.created' AND c.subject = p.id), p.decided_at)
    FROM proven p JOIN organizations o ON o.id = p.organization_id
    ON CONFLICT (id) DO UPDATE SET audience = 'user', recipient_user_id = excluded.recipient_user_id,
        payload = notifications.payload || (excluded.payload - 'inviter_name')
    WHERE notifications.kind = 'invitation.received' AND notifications.audience = 'mailbox'
    RETURNING id, recipient_user_id
)
INSERT INTO notification_user_states(notification_id, user_id, dismissed_at)
SELECT r.id, r.recipient_user_id, coalesce(i.accepted_at, i.declined_at)
FROM restored r JOIN invitations i ON i.id = r.id
ON CONFLICT (notification_id, user_id) DO UPDATE SET dismissed_at = coalesce(
    notification_user_states.dismissed_at, greatest(notification_user_states.read_at, excluded.dismissed_at)
);
