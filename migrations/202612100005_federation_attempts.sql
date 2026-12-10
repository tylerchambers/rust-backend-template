-- Temporary exchange material is derived with a server-side key, not persisted.
CREATE TABLE federation_attempts (
    state_hash bytea PRIMARY KEY CHECK (octet_length(state_hash) = 32),
    browser_hash bytea NOT NULL CHECK (octet_length(browser_hash) = 32),
    connection_id text NOT NULL REFERENCES federation_connections(id),
    organization_id uuid,
    purpose text NOT NULL CHECK (purpose IN ('sign_in','link','enroll','unlock','test')),
    user_id uuid REFERENCES users(id) ON DELETE CASCADE,
    session_id uuid REFERENCES sessions(id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL DEFAULT (clock_timestamp() + interval '10 minutes'),
    CHECK ((user_id IS NULL) = (session_id IS NULL)),
    CHECK ((purpose = 'sign_in') = (session_id IS NULL))
);
CREATE INDEX federation_attempt_expiry ON federation_attempts(expires_at);
GRANT SELECT, INSERT, DELETE ON federation_attempts TO template_app;
