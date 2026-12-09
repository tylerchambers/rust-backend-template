-- Discovery sees only the caller's memberships. Evaluate each candidate inside
-- its own tenant context so disabled and non-admin members are counted too.
-- The function's SET clause restores the caller's tenant context on return.
CREATE FUNCTION public.account_deletion_blocker(target uuid, account_id uuid)
RETURNS TABLE (id uuid, name text, archived boolean, only_member boolean)
LANGUAGE plpgsql SECURITY INVOKER SET search_path = pg_catalog, pg_temp SET app.organization_id = '' AS $$
BEGIN
    PERFORM set_config('app.organization_id', target::text, true);
    RETURN QUERY
        SELECT o.id, o.name, o.archived, NOT EXISTS (
            SELECT FROM public.memberships m WHERE m.organization_id = target AND m.user_id <> account_id
        ) FROM public.organizations o
        JOIN public.memberships own ON own.organization_id = o.id AND own.user_id = account_id
        JOIN public.users caller ON caller.id = own.user_id
        WHERE o.id = target AND own.is_admin AND NOT caller.disabled AND NOT EXISTS (
            SELECT FROM public.memberships m JOIN public.users u ON u.id = m.user_id
            WHERE m.organization_id = target AND m.user_id <> account_id AND m.is_admin AND NOT u.disabled
        );
END;
$$;
REVOKE ALL ON FUNCTION public.account_deletion_blocker(uuid, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.account_deletion_blocker(uuid, uuid) TO template_app;

-- The runtime still has no DELETE privilege on organizations. This capability
-- verifies the bearer, never a caller-supplied account ID or stored digest. The org row
-- lock serializes lifecycle and membership writes and also blocks FK inserts.
CREATE FUNCTION public.delete_account_exit_organization(target uuid, bearer text, reviewed_archived boolean, correlation uuid)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp SET app.organization_id = '' AS $$
DECLARE
    bearer_digest bytea := sha256(convert_to(bearer, 'UTF8'));
    account_id uuid;
    session_id uuid;
    recent boolean;
    live_until timestamptz;
    fresh_until timestamptz;
BEGIN
    PERFORM set_config('app.organization_id', target::text, true);
    SELECT s.user_id, s.id, s.created_at > clock_timestamp() - interval '10 minutes'
        INTO account_id, session_id, recent
        FROM public.sessions s JOIN public.users u ON u.id = s.user_id
        WHERE s.token_hash = bearer_digest AND NOT u.disabled AND s.revoked_at IS NULL
            AND s.expires_at > clock_timestamp() AND s.last_seen_at > clock_timestamp() - interval '30 minutes';
    IF NOT FOUND THEN RAISE EXCEPTION 'inactive session' USING ERRCODE = 'AE401'; END IF;
    IF NOT recent THEN RAISE EXCEPTION 'recent sign-in required' USING ERRCODE = 'AE403'; END IF;
    IF NOT EXISTS (SELECT FROM public.memberships WHERE organization_id = target AND user_id = account_id AND is_admin) THEN
        RAISE EXCEPTION 'not a blocking organization' USING ERRCODE = 'AE404';
    END IF;

    PERFORM id FROM public.organizations WHERE id = target FOR UPDATE;
    PERFORM id FROM public.users WHERE id = account_id FOR SHARE;
    PERFORM id FROM public.sessions WHERE id = session_id FOR UPDATE;
    -- Fresh statements after the lock waits: prechecks never authorize deletion.
    UPDATE public.sessions s SET last_seen_at = clock_timestamp() FROM public.users u
        WHERE s.id = session_id AND s.token_hash = bearer_digest AND u.id = s.user_id AND NOT u.disabled
            AND s.revoked_at IS NULL AND s.expires_at > clock_timestamp()
            AND s.last_seen_at > clock_timestamp() - interval '30 minutes'
        RETURNING s.expires_at, s.created_at + interval '10 minutes' INTO live_until, fresh_until;
    IF NOT FOUND THEN RAISE EXCEPTION 'inactive session' USING ERRCODE = 'AE401'; END IF;
    IF fresh_until <= clock_timestamp() THEN RAISE EXCEPTION 'recent sign-in required' USING ERRCODE = 'AE403'; END IF;
    PERFORM user_id FROM public.memberships WHERE organization_id = target AND user_id = account_id AND is_admin FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'not a blocking organization' USING ERRCODE = 'AE404';
    END IF;
    IF NOT EXISTS (SELECT FROM public.account_deletion_blocker(target, account_id) b
            WHERE b.only_member AND b.archived = reviewed_archived) THEN
        RAISE EXCEPTION 'organization changed' USING ERRCODE = 'AE409';
    END IF;
    INSERT INTO public.audit_events(id, organization_id, actor_id, action, subject, correlation_id)
        VALUES (uuidv7(), target, account_id, 'organization.deleted', target, correlation);
    DELETE FROM public.organizations WHERE id = target;
    IF NOT FOUND THEN RAISE EXCEPTION 'not a blocking organization' USING ERRCODE = 'AE404'; END IF;
    -- Cascading project or invitation cleanup may itself wait. Do not publish
    -- even a correctly locked deletion after the sign-in window has closed.
    IF live_until <= clock_timestamp() THEN RAISE EXCEPTION 'inactive session' USING ERRCODE = 'AE401'; END IF;
    IF fresh_until <= clock_timestamp() THEN RAISE EXCEPTION 'recent sign-in required' USING ERRCODE = 'AE403'; END IF;
END;
$$;
REVOKE ALL ON FUNCTION public.delete_account_exit_organization(uuid, text, boolean, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.delete_account_exit_organization(uuid, text, boolean, uuid) TO template_app;
