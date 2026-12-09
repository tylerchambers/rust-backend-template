-- The live verified mailbox, not a second bearer secret, authorizes a response.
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
    IF num_nonnulls(NEW.accepted_at, NEW.revoked_at, NEW.declined_at) > 0
       AND OLD.expires_at <= clock_timestamp() THEN
        RAISE EXCEPTION 'expired invitation cannot transition' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;

ALTER TABLE invitations DROP COLUMN token_hash;
