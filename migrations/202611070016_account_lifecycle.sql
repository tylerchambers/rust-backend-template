-- Keep the opaque ID referenced by immutable tenant audit events. A deleted
-- account has no mailbox and cannot be enabled without a verified identity.
ALTER TABLE users ALTER COLUMN email DROP NOT NULL,
    ADD CONSTRAINT users_enabled_email CHECK (email IS NOT NULL OR disabled);

CREATE TABLE email_change_proofs (
    user_id uuid PRIMARY KEY REFERENCES users(id),
    session_id uuid NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    new_email text NOT NULL CHECK (new_email=lower(new_email)),
    token_hash bytea NOT NULL UNIQUE CHECK (octet_length(token_hash)=32),
    code_mac bytea NOT NULL CHECK (octet_length(code_mac)=32),
    expires_at timestamptz NOT NULL DEFAULT (clock_timestamp()+interval '10 minutes')
);
GRANT SELECT,INSERT,UPDATE,DELETE ON email_change_proofs TO template_app;
CREATE INDEX magic_links_mailbox ON magic_links(email);

ALTER TABLE identity_audit DROP CONSTRAINT identity_audit_action_check,
    ADD CONSTRAINT identity_audit_action_check CHECK (action IN (
        'identity.created','identity.status_changed','identity.email_changed','identity.deleted',
        'session.created','session.rotated','session.revoked'
    ));
-- Keep audit append-only to the runtime. Do not put either mailbox in it.
CREATE FUNCTION audit_verified_email_change() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
    INSERT INTO public.identity_audit(user_id,action)
    VALUES (NEW.id, CASE WHEN NEW.email IS NULL THEN 'identity.deleted' ELSE 'identity.email_changed' END);
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION audit_verified_email_change() FROM PUBLIC;
CREATE TRIGGER verified_email_audit AFTER UPDATE OF email ON users FOR EACH ROW
    WHEN (OLD.email IS DISTINCT FROM NEW.email) EXECUTE FUNCTION audit_verified_email_change();
