CREATE TABLE notifications (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    kind text NOT NULL CHECK (kind IN ('project.created', 'invitation.accepted')),
    audience text NOT NULL CHECK (audience IN ('organization', 'user')),
    recipient_user_id uuid REFERENCES users(id),
    actor_id uuid NOT NULL REFERENCES users(id),
    subject_id uuid NOT NULL,
    payload jsonb NOT NULL CHECK (jsonb_typeof(payload) = 'object'),
    dedupe_key text NOT NULL UNIQUE,
    occurred_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK ((audience = 'organization' AND recipient_user_id IS NULL)
        OR (audience = 'user' AND recipient_user_id IS NOT NULL))
);
CREATE INDEX notifications_inbox_time
    ON notifications(occurred_at DESC, id DESC);
CREATE INDEX notifications_user_inbox
    ON notifications(recipient_user_id, occurred_at DESC, id DESC) WHERE audience = 'user';

CREATE TABLE notification_user_states (
    notification_id uuid NOT NULL REFERENCES notifications(id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    read_at timestamptz,
    dismissed_at timestamptz,
    PRIMARY KEY(notification_id, user_id),
    CHECK (dismissed_at IS NULL OR read_at IS NULL OR read_at <= dismissed_at)
);
CREATE INDEX notification_user_states_user ON notification_user_states(user_id, notification_id);

ALTER TABLE notifications ENABLE ROW LEVEL SECURITY;
ALTER TABLE notifications FORCE ROW LEVEL SECURITY;
ALTER TABLE notification_user_states ENABLE ROW LEVEL SECURITY;
ALTER TABLE notification_user_states FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant ON notifications FOR INSERT WITH CHECK (
    organization_id = nullif(current_setting('app.organization_id', true), '')::uuid
);
CREATE POLICY recipient_inbox ON notifications FOR SELECT USING (
    (audience = 'organization' AND EXISTS (
        SELECT 1 FROM memberships m
        WHERE m.organization_id = notifications.organization_id
            AND m.user_id = nullif(current_setting('app.notification_user_id', true), '')::uuid
    ))
    OR (audience = 'user'
        AND recipient_user_id = nullif(current_setting('app.notification_user_id', true), '')::uuid)
);
CREATE POLICY own_user ON notification_user_states USING (
    user_id = nullif(current_setting('app.notification_user_id', true), '')::uuid
    AND EXISTS (
        SELECT 1 FROM notifications n WHERE n.id = notification_user_states.notification_id
    )
) WITH CHECK (
    user_id = nullif(current_setting('app.notification_user_id', true), '')::uuid
    AND EXISTS (
        SELECT 1 FROM notifications n WHERE n.id = notification_user_states.notification_id
    )
);

GRANT SELECT,INSERT ON notifications TO template_app;
GRANT SELECT,INSERT,UPDATE ON notification_user_states TO template_app;
