#!/usr/bin/env bash
# Run against an empty, disposable PostgreSQL 19 installation:
# bash tests/system/portal-migration-owner.sh psql -d portal_test
set -euo pipefail
cd "$(dirname "$0")/../.."
if (($# == 0)); then set -- psql; fi

{
    cat <<'SQL'
BEGIN;
DO $$ BEGIN
    IF current_setting('server_version_num')::int / 10000 <> 19 THEN
        RAISE EXCEPTION 'The portal migration fixture requires PostgreSQL 19';
    END IF;
    IF to_regrole('template_app') IS NOT NULL THEN
        RAISE EXCEPTION 'Run the portal migration fixture before installing the template roles';
    END IF;
END $$;
CREATE ROLE portal_test_login;
CREATE ROLE portal_test_owner CREATEROLE NOSUPERUSER NOBYPASSRLS;
CREATE ROLE portal_test_observer;
GRANT portal_test_owner TO portal_test_login WITH SET TRUE, INHERIT FALSE;
ALTER DATABASE :"DBNAME" OWNER TO portal_test_owner;
-- Required by the existing account-exit functions' SET clauses on a fresh installation.
GRANT SET ON PARAMETER "app.organization_id" TO portal_test_owner;
SET LOCAL SESSION AUTHORIZATION portal_test_login;
SET LOCAL ROLE portal_test_owner;
-- SQLx creates its ledger before running the first application migration.
-- This fixture exercises the historical table ACL, not SQLx's ledger contents.
CREATE TABLE public._sqlx_migrations (version bigint PRIMARY KEY);
SQL
    # The portal only uses the application schema, not River's separately installed tables.
    for migration in migrations/202611*.sql migrations/20261209*.sql; do
        [[ $migration == migrations/202611070007_river_runtime_privileges.sql ]] || cat "$migration"
    done
    cat <<'SQL'
-- The installer may already have non-portal grants and deployment-specific defaults.
GRANT CREATE ON SCHEMA public TO portal_test_observer;
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT EXECUTE ON FUNCTIONS TO portal_test_observer;
CREATE FUNCTION public.portal_test_existing() RETURNS int LANGUAGE sql AS 'SELECT 1';
REVOKE EXECUTE ON FUNCTION public.portal_test_existing() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.portal_test_existing() TO template_app;
SET LOCAL createrole_self_grant = 'set, inherit';
SQL
    for migration in migrations/20261210000{1,2,3}_*.sql; do
        cat "$migration"
        cat <<'SQL'
DO $$
DECLARE principal regrole;
BEGIN
    IF current_user <> 'portal_test_owner' THEN
        RAISE EXCEPTION 'Migration did not restore its original role';
    END IF;
    FOR principal IN SELECT oid FROM pg_roles
        WHERE rolname IN ('platform_identity_writer','platform_projection_reader','template_operator_issuer')
    LOOP
        IF has_schema_privilege(principal, 'public', 'CREATE') THEN
            RAISE EXCEPTION 'Migration left CREATE on public for %', principal;
        END IF;
        -- PostgreSQL grants CREATEROLE creators an ADMIN-only membership. Nothing else survives.
        IF NOT (SELECT count(*) = 1 AND bool_and(member = 'portal_test_owner'::regrole
                    AND admin_option AND NOT set_option AND NOT inherit_option)
                FROM pg_auth_members WHERE roleid = principal) THEN
            RAISE EXCEPTION 'Unexpected membership options for %', principal;
        END IF;
    END LOOP;
END $$;
SQL
    done
    cat <<'SQL'
CREATE FUNCTION public.portal_test_new() RETURNS int LANGUAGE sql AS 'SELECT 2';
REVOKE EXECUTE ON FUNCTION public.portal_test_new() FROM PUBLIC;
DO $$
DECLARE
    capability record;
    routine regprocedure;
    acl_ok boolean;
BEGIN
    FOR capability IN SELECT * FROM (VALUES
        ('platform_identity_writer', ARRAY['portal_test_owner'], ARRAY[
            'public.bootstrap_platform_operator(text,text)']),
        ('platform_identity_writer', ARRAY['template_operator_issuer'], ARRAY[
            'public.issue_operator_code(text,bytea)', 'public.consume_operator_code(text,bytea,bytea)']),
        ('platform_identity_writer', ARRAY['platform_projection_reader','template_app'], ARRAY[
            'public.authorize_operator(text)']),
        ('platform_identity_writer', ARRAY['template_app'], ARRAY[
            'public.current_platform_operator(text)', 'public.logout_platform_operator(text)',
            'public.append_operator_audit(text,text,text,uuid,uuid,uuid,text,bigint)',
            'public.provision_platform_operator(text,text,uuid,text)', 'public.revoke_platform_operator(text,uuid,uuid,text)']),
        ('platform_projection_reader', ARRAY['template_app'], ARRAY[
            'public.platform_read_accounts(text,uuid,uuid,text)', 'public.platform_read_organizations(text,uuid,uuid,text)',
            'public.platform_read_projects(text,uuid,uuid,uuid,text)', 'public.platform_read_invitations(text,uuid,uuid,uuid,text)',
            'public.platform_read_operators(text,uuid,uuid,text)', 'public.platform_read_account_memberships(text,uuid,uuid,text)',
            'public.platform_read_organization_members(text,uuid,uuid,text)',
            'public.platform_read_audit_log(text,uuid,uuid,text,text,timestamptz,timestamptz,text)',
            'public.platform_admin_organizations(text,uuid)'])
    ) AS expected(owner_name, callers, routines) LOOP
        FOREACH routine IN ARRAY capability.routines::regprocedure[] LOOP
            SELECT p.proowner = capability.owner_name::regrole AND p.prosecdef
                AND NOT bool_or(a.is_grantable)
                AND array_agg(a.grantee ORDER BY a.grantee) = ARRAY(
                    SELECT r::regrole::oid FROM unnest(capability.callers || ARRAY[capability.owner_name]) r ORDER BY 1)
            INTO acl_ok FROM pg_proc p, LATERAL aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a
            WHERE p.oid = routine GROUP BY p.proowner, p.prosecdef;
            IF acl_ok IS DISTINCT FROM true THEN
                RAISE EXCEPTION 'Incorrect owner or EXECUTE ACL on %', routine;
            END IF;
        END LOOP;
    END LOOP;

    IF NOT has_schema_privilege('portal_test_observer', 'public', 'CREATE') OR
       NOT has_function_privilege('portal_test_observer', 'public.portal_test_new()', 'EXECUTE') OR
       NOT has_function_privilege('portal_test_observer', 'public.portal_test_existing()', 'EXECUTE') OR
       NOT has_function_privilege('template_app', 'public.portal_test_existing()', 'EXECUTE') THEN
        RAISE EXCEPTION 'Portal migrations removed unrelated grants';
    END IF;
END $$;

-- Actually exercise the owner-only entry point after its membership has been released.
SELECT public.bootstrap_platform_operator('fixture@example.test', 'Portal migration fixture');
ROLLBACK;
SQL
} | "$@" -X -v ON_ERROR_STOP=1 -q -f -
