-- Enforce invitation lifecycle invariants at the persistence boundary:
-- 1. Undelivered invitations carry NULL token_hash instead of a throwaway secret.
-- 2. Delivered token hashes are always 32-byte SHA-256 digests.
-- 3. Terminal outcomes (accepted vs. revoked) are mutually exclusive.
-- 4. An undelivered invitation cannot be accepted.
-- 5. Accepted, revoked, and expired invitations cannot transition further.
ALTER TABLE invitations
    ALTER COLUMN token_hash DROP NOT NULL;

ALTER TABLE invitations
    ADD CONSTRAINT invitations_token_hash_length
        CHECK (token_hash IS NULL OR octet_length(token_hash) = 32),
    ADD CONSTRAINT invitations_terminal_state_exclusive
        CHECK (NOT (accepted_at IS NOT NULL AND revoked_at IS NOT NULL)),
    ADD CONSTRAINT invitations_accepted_requires_delivery
        CHECK (accepted_at IS NULL OR token_hash IS NOT NULL);

CREATE FUNCTION enforce_invitation_lifecycle() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
    IF OLD.accepted_at IS NOT NULL OR OLD.revoked_at IS NOT NULL THEN
        RAISE EXCEPTION 'terminal invitation cannot transition'
            USING ERRCODE = '23514';
    END IF;
    IF NEW.email IS DISTINCT FROM OLD.email
       OR NEW.invited_by_user_id IS DISTINCT FROM OLD.invited_by_user_id
       OR NEW.is_admin IS DISTINCT FROM OLD.is_admin
       OR NEW.organization_id IS DISTINCT FROM OLD.organization_id THEN
        RAISE EXCEPTION 'invitation terms are immutable'
            USING ERRCODE = '23514';
    END IF;
    IF (NEW.accepted_at IS NOT NULL
        OR NEW.revoked_at IS NOT NULL
        OR NEW.token_hash IS DISTINCT FROM OLD.token_hash)
       AND OLD.expires_at <= clock_timestamp() THEN
        RAISE EXCEPTION 'expired invitation cannot transition'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;

CREATE TRIGGER invitations_lifecycle_guard
    BEFORE UPDATE ON invitations
    FOR EACH ROW
    EXECUTE FUNCTION enforce_invitation_lifecycle();
