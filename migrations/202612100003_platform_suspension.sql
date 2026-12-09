-- Suspension must guard every admin membership, including archived workspaces
-- and rows beyond the portal's page limit. Only discovery runs as the projection
-- reader: all locks and changes run in the ordinary FORCE RLS tenant context.
GRANT CREATE ON SCHEMA public TO platform_projection_reader;
GRANT platform_projection_reader TO CURRENT_USER WITH SET TRUE, INHERIT FALSE;
SELECT set_config('app.portal_migration_role', current_setting('role'), true);
SET LOCAL ROLE platform_projection_reader;

CREATE FUNCTION public.platform_admin_organizations(bearer text, account_id uuid)
RETURNS SETOF uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
BEGIN
    IF public.authorize_operator(bearer) IS NULL THEN
        RAISE EXCEPTION 'inactive operator session' USING ERRCODE = 'OP401';
    END IF;
    RETURN QUERY SELECT m.organization_id FROM public.memberships m
        WHERE m.user_id = account_id AND m.is_admin;
END;
$$;
REVOKE ALL ON FUNCTION public.platform_admin_organizations(text, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.platform_admin_organizations(text, uuid) TO template_app;

SELECT set_config('role', current_setting('app.portal_migration_role'), true);
REVOKE platform_projection_reader FROM CURRENT_USER;
REVOKE CREATE ON SCHEMA public FROM platform_projection_reader;
