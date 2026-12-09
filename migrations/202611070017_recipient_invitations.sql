ALTER TABLE invitations
    ADD COLUMN declined_at timestamptz,
    DROP CONSTRAINT invitations_terminal_state_exclusive,
    ADD CONSTRAINT invitations_terminal_state_exclusive
        CHECK (num_nonnulls(accepted_at, revoked_at, declined_at) <= 1);

CREATE OR REPLACE FUNCTION enforce_invitation_lifecycle() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
    IF num_nonnulls(OLD.accepted_at, OLD.revoked_at, OLD.declined_at) > 0 THEN
        RAISE EXCEPTION 'terminal invitation cannot transition' USING ERRCODE = '23514';
    END IF;
    IF NEW.email IS DISTINCT FROM OLD.email
       OR NEW.invited_by_user_id IS DISTINCT FROM OLD.invited_by_user_id
       OR NEW.is_admin IS DISTINCT FROM OLD.is_admin
       OR NEW.organization_id IS DISTINCT FROM OLD.organization_id THEN
        RAISE EXCEPTION 'invitation terms are immutable' USING ERRCODE = '23514';
    END IF;
    IF (num_nonnulls(NEW.accepted_at, NEW.revoked_at, NEW.declined_at) > 0
        OR NEW.token_hash IS DISTINCT FROM OLD.token_hash)
       AND OLD.expires_at <= clock_timestamp() THEN
        RAISE EXCEPTION 'expired invitation cannot transition' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;

CREATE INDEX invitations_pending_recipient ON invitations(email, id)
    WHERE accepted_at IS NULL AND revoked_at IS NULL AND declined_at IS NULL;

-- Discovery only: the application sets this local context from the live
-- account row, never a request parameter. It confers no tenant write access.
CREATE POLICY recipient_inbox ON invitations FOR SELECT USING (
    email = nullif(current_setting('app.invitation_recipient', true), '')
    AND accepted_at IS NULL AND revoked_at IS NULL AND declined_at IS NULL
    AND expires_at > clock_timestamp()
);
CREATE POLICY recipient_inbox ON organizations FOR SELECT USING (
    EXISTS (SELECT 1 FROM invitations i WHERE i.organization_id = organizations.id
        AND i.email = nullif(current_setting('app.invitation_recipient', true), '')
        AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.declined_at IS NULL
        AND i.expires_at > clock_timestamp())
);
