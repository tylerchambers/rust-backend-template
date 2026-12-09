-- Only the owners of these fixed, bearer-checked functions see cross-tenant rows.
-- Runtime cannot SET ROLE to the reader or select secret-bearing columns through it.
GRANT USAGE ON SCHEMA public TO platform_projection_reader;
GRANT SELECT (id, email, disabled, verified_at) ON public.users TO platform_projection_reader;
GRANT SELECT (id, name, archived) ON public.organizations TO platform_projection_reader;
GRANT SELECT (id, name, organization_id, archived, version) ON public.projects TO platform_projection_reader;
GRANT SELECT (organization_id, user_id, is_admin) ON public.memberships TO platform_projection_reader;
GRANT SELECT (id, email, organization_id, is_admin, expires_at, accepted_at, declined_at, revoked_at)
    ON public.invitations TO platform_projection_reader;
GRANT SELECT (id, email, revoked_at, created_at) ON public.platform_operators TO platform_projection_reader;
GRANT SELECT (id, operator_id, action, resource_type, target_id, organization_id, occurred_at, correlation_id, reason, reviewed_version)
    ON public.operator_audit_events TO platform_projection_reader;
CREATE POLICY platform_projection ON public.organizations FOR SELECT TO platform_projection_reader USING (true);
CREATE POLICY platform_projection ON public.projects FOR SELECT TO platform_projection_reader USING (true);
CREATE POLICY platform_projection ON public.invitations FOR SELECT TO platform_projection_reader USING (true);
CREATE POLICY platform_projection ON public.memberships FOR SELECT TO platform_projection_reader USING (true);
CREATE POLICY platform_projection ON public.platform_operators FOR SELECT TO platform_projection_reader USING (true);
CREATE POLICY platform_projection ON public.operator_audit_events FOR SELECT TO platform_projection_reader USING (true);

GRANT CREATE ON SCHEMA public TO platform_projection_reader;
GRANT platform_projection_reader TO CURRENT_USER WITH SET TRUE, INHERIT FALSE;
SELECT set_config('app.portal_migration_role', current_setting('role'), true);
SET LOCAL ROLE platform_projection_reader;

CREATE FUNCTION public.platform_read_accounts(bearer text, exact_id uuid, after_id uuid, q text)
RETURNS TABLE (id uuid, email text, disabled boolean, verified_at timestamptz)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF public.authorize_operator(bearer) IS NULL THEN
        RAISE EXCEPTION 'inactive operator session' USING ERRCODE = 'OP401';
    END IF;
    RETURN QUERY
        SELECT u.id, u.email, u.disabled, u.verified_at FROM public.users u
        WHERE (exact_id IS NULL OR u.id = exact_id)
          AND (after_id IS NULL OR u.id > after_id)
          AND u.email IS NOT NULL
          AND (q = '' OR u.id::text = q OR strpos(lower(u.email), lower(q)) > 0)
        ORDER BY u.id LIMIT 50;
END;
$$;
REVOKE ALL ON FUNCTION public.platform_read_accounts(text, uuid, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.platform_read_accounts(text, uuid, uuid, text) TO template_app;

CREATE FUNCTION public.platform_read_organizations(bearer text, exact_id uuid, after_id uuid, q text)
RETURNS TABLE (id uuid, name text, archived boolean)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF public.authorize_operator(bearer) IS NULL THEN
        RAISE EXCEPTION 'inactive operator session' USING ERRCODE = 'OP401';
    END IF;
    RETURN QUERY
        SELECT o.id, o.name, o.archived FROM public.organizations o
        WHERE (exact_id IS NULL OR o.id = exact_id)
          AND (after_id IS NULL OR o.id > after_id)
          AND (q = '' OR o.id::text = q OR strpos(lower(o.name), lower(q)) > 0)
        ORDER BY o.id LIMIT 50;
END;
$$;
REVOKE ALL ON FUNCTION public.platform_read_organizations(text, uuid, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.platform_read_organizations(text, uuid, uuid, text) TO template_app;

CREATE FUNCTION public.platform_read_projects(bearer text, exact_id uuid, after_id uuid, org uuid, q text)
RETURNS TABLE (id uuid, name text, organization_id uuid, organization_name text, organization_archived boolean, archived boolean, version bigint)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF public.authorize_operator(bearer) IS NULL THEN
        RAISE EXCEPTION 'inactive operator session' USING ERRCODE = 'OP401';
    END IF;
    RETURN QUERY
        SELECT p.id, p.name, o.id, o.name, o.archived, p.archived, p.version
        FROM public.projects p JOIN public.organizations o ON o.id = p.organization_id
        WHERE (exact_id IS NULL OR p.id = exact_id)
          AND (after_id IS NULL OR p.id > after_id)
          AND (org IS NULL OR p.organization_id = org)
          AND (q = '' OR p.id::text = q OR strpos(lower(p.name), lower(q)) > 0 OR strpos(lower(o.name), lower(q)) > 0)
        ORDER BY p.id LIMIT 50;
END;
$$;
REVOKE ALL ON FUNCTION public.platform_read_projects(text, uuid, uuid, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.platform_read_projects(text, uuid, uuid, uuid, text) TO template_app;

CREATE FUNCTION public.platform_read_invitations(bearer text, exact_id uuid, after_id uuid, org uuid, q text)
RETURNS TABLE (id uuid, email text, organization_id uuid, organization_name text, organization_archived boolean,
               is_admin boolean, accepted boolean, revoked boolean, declined boolean, expired boolean, expires_at timestamptz)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF public.authorize_operator(bearer) IS NULL THEN
        RAISE EXCEPTION 'inactive operator session' USING ERRCODE = 'OP401';
    END IF;
    RETURN QUERY
        SELECT i.id, i.email, o.id, o.name, o.archived, i.is_admin,
               i.accepted_at IS NOT NULL, i.revoked_at IS NOT NULL, i.declined_at IS NOT NULL,
               i.expires_at <= clock_timestamp(), i.expires_at
        FROM public.invitations i JOIN public.organizations o ON o.id = i.organization_id
        WHERE (exact_id IS NULL OR i.id = exact_id)
          AND (after_id IS NULL OR i.id > after_id)
          AND (org IS NULL OR i.organization_id = org)
          AND (q = '' OR i.id::text = q OR strpos(lower(i.email), lower(q)) > 0 OR strpos(lower(o.name), lower(q)) > 0)
        ORDER BY i.id LIMIT 50;
END;
$$;
REVOKE ALL ON FUNCTION public.platform_read_invitations(text, uuid, uuid, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.platform_read_invitations(text, uuid, uuid, uuid, text) TO template_app;

CREATE FUNCTION public.platform_read_operators(bearer text, exact_id uuid, after_id uuid, q text)
RETURNS TABLE (id uuid, email text, revoked boolean, created_at timestamptz)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF public.authorize_operator(bearer) IS NULL THEN
        RAISE EXCEPTION 'inactive operator session' USING ERRCODE = 'OP401';
    END IF;
    RETURN QUERY
        SELECT op.id, op.email, op.revoked_at IS NOT NULL, op.created_at FROM public.platform_operators op
        WHERE (exact_id IS NULL OR op.id = exact_id)
          AND (after_id IS NULL OR op.id > after_id)
          AND (q = '' OR op.id::text = q OR strpos(lower(op.email), lower(q)) > 0)
        ORDER BY op.id LIMIT 50;
END;
$$;
REVOKE ALL ON FUNCTION public.platform_read_operators(text, uuid, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.platform_read_operators(text, uuid, uuid, text) TO template_app;

CREATE FUNCTION public.platform_read_account_memberships(bearer text, exact_id uuid, after_id uuid, q text)
RETURNS TABLE (account_id uuid, email text, disabled boolean, organization_id uuid, organization_name text, is_admin boolean)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF public.authorize_operator(bearer) IS NULL THEN
        RAISE EXCEPTION 'inactive operator session' USING ERRCODE = 'OP401';
    END IF;
    RETURN QUERY
        SELECT u.id, u.email, u.disabled, o.id, o.name, m.is_admin
        FROM public.memberships m JOIN public.users u ON u.id = m.user_id
        JOIN public.organizations o ON o.id = m.organization_id
        WHERE m.user_id = exact_id AND (after_id IS NULL OR m.organization_id > after_id)
          AND u.email IS NOT NULL AND (q = '' OR m.organization_id::text = q OR strpos(lower(o.name), lower(q)) > 0)
        ORDER BY m.organization_id LIMIT 50;
END;
$$;
REVOKE ALL ON FUNCTION public.platform_read_account_memberships(text, uuid, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.platform_read_account_memberships(text, uuid, uuid, text) TO template_app;

CREATE FUNCTION public.platform_read_organization_members(bearer text, exact_id uuid, after_id uuid, q text)
RETURNS TABLE (account_id uuid, email text, disabled boolean, organization_id uuid, organization_name text, is_admin boolean)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF public.authorize_operator(bearer) IS NULL THEN
        RAISE EXCEPTION 'inactive operator session' USING ERRCODE = 'OP401';
    END IF;
    RETURN QUERY
        SELECT u.id, u.email, u.disabled, o.id, o.name, m.is_admin
        FROM public.memberships m JOIN public.users u ON u.id = m.user_id
        JOIN public.organizations o ON o.id = m.organization_id
        WHERE m.organization_id = exact_id AND (after_id IS NULL OR m.user_id > after_id)
          AND u.email IS NOT NULL AND (q = '' OR m.user_id::text = q OR strpos(lower(u.email), lower(q)) > 0)
        ORDER BY m.user_id LIMIT 50;
END;
$$;
REVOKE ALL ON FUNCTION public.platform_read_organization_members(text, uuid, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.platform_read_organization_members(text, uuid, uuid, text) TO template_app;

CREATE FUNCTION public.platform_read_audit_log(bearer text, after_id uuid, actor uuid, action_filter text, resource_filter text, since timestamptz, until_time timestamptz, q text)
RETURNS TABLE (id uuid, operator_id uuid, action text, resource_type text, target_id uuid, organization_id uuid, occurred_at timestamptz, correlation_id uuid, reason text, reviewed_version bigint)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF public.authorize_operator(bearer) IS NULL THEN
        RAISE EXCEPTION 'inactive operator session' USING ERRCODE = 'OP401';
    END IF;
    RETURN QUERY
        SELECT e.id, e.operator_id, e.action, e.resource_type, e.target_id, e.organization_id,
               e.occurred_at, e.correlation_id, e.reason, e.reviewed_version
        FROM public.operator_audit_events e
        WHERE (after_id IS NULL OR (e.occurred_at, e.id) < (
              SELECT a.occurred_at, a.id FROM public.operator_audit_events a WHERE a.id = after_id))
          AND (actor IS NULL OR e.operator_id = actor)
          AND (action_filter IS NULL OR e.action = action_filter)
          AND (resource_filter IS NULL OR e.resource_type = resource_filter)
          AND (since IS NULL OR e.occurred_at >= since) AND (until_time IS NULL OR e.occurred_at < until_time)
          AND (q = '' OR e.id::text = q OR e.target_id::text = q OR e.correlation_id::text = q
               OR strpos(lower(e.action), lower(q)) > 0 OR strpos(lower(e.resource_type), lower(q)) > 0
               OR strpos(lower(e.reason), lower(q)) > 0)
        ORDER BY e.occurred_at DESC, e.id DESC LIMIT 50;
END;
$$;
REVOKE ALL ON FUNCTION public.platform_read_audit_log(text, uuid, uuid, text, text, timestamptz, timestamptz, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.platform_read_audit_log(text, uuid, uuid, text, text, timestamptz, timestamptz, text) TO template_app;

SELECT set_config('role', current_setting('app.portal_migration_role'), true);
REVOKE platform_projection_reader FROM CURRENT_USER;
REVOKE CREATE ON SCHEMA public FROM platform_projection_reader;
