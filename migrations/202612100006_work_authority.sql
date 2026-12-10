-- Additional admission, never a substitute for row visibility, a membership,
-- a mailbox-addressed invitation, or an administrator check. Switch the RLS
-- context *inside* the function: account feeds do not select a tenant, and an
-- invisible policy must never be mistaken for disabled enforcement.
CREATE FUNCTION public.work_access_until(caller uuid, credential uuid, tenant uuid, member_only boolean DEFAULT false)
RETURNS timestamptz LANGUAGE plpgsql SECURITY INVOKER
SET search_path = pg_catalog, pg_temp SET app.organization_id = '' AS $$
DECLARE
    scoped uuid;
    local_until timestamptz;
    required_connection text;
    proof_until timestamptz;
BEGIN
    PERFORM set_config('app.organization_id', tenant::text, true);
    SELECT s.work_organization_id, least(s.expires_at, s.last_seen_at + interval '30 minutes')
        INTO scoped, local_until FROM public.sessions s JOIN public.users u ON u.id=s.user_id
        WHERE s.id=credential AND s.user_id=caller AND s.revoked_at IS NULL AND NOT u.disabled;
    IF NOT FOUND OR (scoped IS NOT NULL AND scoped <> tenant) THEN RETURN NULL; END IF;
    SELECT connection_id INTO required_connection FROM public.organization_sso_policies WHERE organization_id=tenant;
    IF scoped IS NULL AND required_connection IS NULL THEN RETURN local_until; END IF;
    IF member_only AND NOT EXISTS (SELECT FROM public.memberships WHERE user_id=caller AND organization_id=tenant)
        THEN RETURN NULL; END IF;
    SELECT max(least(p.expires_at, local_until)) INTO proof_until
        FROM public.session_work_proofs p JOIN public.work_bindings b
          ON (b.id,b.user_id,b.organization_id,b.connection_id)=(p.binding_id,p.user_id,p.organization_id,p.connection_id)
        WHERE p.session_id=credential AND p.user_id=caller AND p.organization_id=tenant
          AND (required_connection IS NULL OR p.connection_id=required_connection);
    RETURN proof_until;
END $$;
REVOKE ALL ON FUNCTION public.work_access_until(uuid,uuid,uuid,boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.work_access_until(uuid,uuid,uuid,boolean) TO template_app;

CREATE OR REPLACE FUNCTION public.delete_account_exit_organization(target uuid, bearer text, reviewed_archived boolean, correlation uuid)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp SET app.organization_id = '' AS $$
DECLARE
    bearer_digest bytea := sha256(convert_to(bearer, 'UTF8'));
    account_id uuid;
    session_id uuid;
    scoped uuid;
    work_until timestamptz;
    recent boolean;
    live_until timestamptz;
    fresh_until timestamptz;
BEGIN
    PERFORM set_config('app.organization_id', target::text, true);
    SELECT s.user_id, s.id, s.work_organization_id, s.created_at > clock_timestamp() - interval '10 minutes'
        INTO account_id, session_id, scoped, recent
        FROM public.sessions s JOIN public.users u ON u.id = s.user_id
        WHERE s.token_hash = bearer_digest AND NOT u.disabled AND s.revoked_at IS NULL
            AND s.expires_at > clock_timestamp() AND s.last_seen_at > clock_timestamp() - interval '30 minutes';
    IF NOT FOUND THEN RAISE EXCEPTION 'inactive session' USING ERRCODE = 'AE401'; END IF;
    IF scoped IS NOT NULL THEN RAISE EXCEPTION 'account sign-in required' USING ERRCODE = 'AE423'; END IF;
    IF NOT recent THEN RAISE EXCEPTION 'recent sign-in required' USING ERRCODE = 'AE403'; END IF;
    IF NOT EXISTS (SELECT FROM public.memberships WHERE organization_id = target AND user_id = account_id AND is_admin) THEN
        RAISE EXCEPTION 'not a blocking organization' USING ERRCODE = 'AE404';
    END IF;

    PERFORM id FROM public.organizations WHERE id = target FOR UPDATE;
    PERFORM id FROM public.users WHERE id = account_id FOR SHARE;
    PERFORM id FROM public.sessions WHERE id = session_id FOR UPDATE;
    -- Fresh statements after the lock waits: prechecks never authorize deletion.
    UPDATE public.sessions s SET last_seen_at = clock_timestamp() FROM public.users u
        WHERE s.id = session_id AND s.work_organization_id IS NULL AND s.token_hash = bearer_digest AND u.id = s.user_id AND NOT u.disabled
            AND s.revoked_at IS NULL AND s.expires_at > clock_timestamp()
            AND s.last_seen_at > clock_timestamp() - interval '30 minutes'
        RETURNING s.expires_at, s.created_at + interval '10 minutes' INTO live_until, fresh_until;
    IF NOT FOUND THEN RAISE EXCEPTION 'inactive session' USING ERRCODE = 'AE401'; END IF;
    IF fresh_until <= clock_timestamp() THEN RAISE EXCEPTION 'recent sign-in required' USING ERRCODE = 'AE403'; END IF;
    PERFORM user_id FROM public.memberships WHERE organization_id = target AND user_id = account_id AND is_admin FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'not a blocking organization' USING ERRCODE = 'AE404';
    END IF;
    work_until := public.work_access_until(account_id, session_id, target);
    IF work_until IS NULL OR work_until <= clock_timestamp() THEN
        RAISE EXCEPTION 'work sign-in required' USING ERRCODE = 'AE423';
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
    IF work_until <= clock_timestamp() THEN RAISE EXCEPTION 'work sign-in required' USING ERRCODE = 'AE423'; END IF;
END;
$$;
