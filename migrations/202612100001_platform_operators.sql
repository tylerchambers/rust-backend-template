-- The HTTP/worker role gets named capabilities, not operator directory, audit,
-- challenge or session table privileges. This role owns only the function bodies.
-- SQLx runs this file in a transaction. Keep the creator's permanent ADMIN
-- option separate from the temporary memberships used to install functions.
SET LOCAL createrole_self_grant = '';
CREATE ROLE platform_identity_writer NOLOGIN NOSUPERUSER NOBYPASSRLS;
CREATE ROLE platform_projection_reader NOLOGIN NOSUPERUSER NOBYPASSRLS;
-- Only the API's segregated issuer connection can write a challenge and
-- exchange its proof. The ordinary runtime login cannot mint an operator session.
CREATE ROLE template_operator_issuer NOLOGIN NOSUPERUSER NOBYPASSRLS;
GRANT USAGE ON SCHEMA public TO platform_identity_writer, template_operator_issuer;

CREATE TABLE public.platform_operators (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    email text NOT NULL UNIQUE CHECK (email = lower(btrim(email)) AND length(email) BETWEEN 3 AND 254),
    revoked_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE public.operator_login_challenges (
    operator_id uuid NOT NULL REFERENCES public.platform_operators(id),
    code_mac bytea NOT NULL CHECK (octet_length(code_mac) = 32),
    expires_at timestamptz NOT NULL DEFAULT (clock_timestamp() + interval '10 minutes'),
    consumed boolean NOT NULL DEFAULT false,
    PRIMARY KEY (operator_id, code_mac)
);
CREATE UNIQUE INDEX operator_one_current_code ON public.operator_login_challenges(operator_id) WHERE NOT consumed;
CREATE TABLE public.operator_sessions (
    token_hash bytea PRIMARY KEY CHECK (octet_length(token_hash) = 32),
    operator_id uuid NOT NULL REFERENCES public.platform_operators(id),
    expires_at timestamptz NOT NULL DEFAULT (clock_timestamp() + interval '8 hours')
);
CREATE INDEX operator_sessions_operator ON public.operator_sessions(operator_id);
CREATE TABLE public.operator_audit_events (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    operator_id uuid NOT NULL REFERENCES public.platform_operators(id),
    action text NOT NULL CHECK (length(action) BETWEEN 1 AND 100),
    resource_type text NOT NULL CHECK (length(resource_type) BETWEEN 1 AND 50),
    target_id uuid NOT NULL,
    -- Keep the recorded identifier even if the affected customer resource is deleted.
    organization_id uuid,
    occurred_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    correlation_id uuid NOT NULL,
    reviewed_version bigint CHECK (reviewed_version > 0),
    reason text NOT NULL CHECK (reason = btrim(reason) AND length(reason) BETWEEN 1 AND 500 AND reason !~ '[[:cntrl:]]')
);
CREATE INDEX operator_audit_page ON public.operator_audit_events(occurred_at DESC, id DESC);
CREATE INDEX operator_audit_actor_page ON public.operator_audit_events(operator_id, occurred_at DESC, id DESC);

ALTER TABLE public.platform_operators ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.platform_operators FORCE ROW LEVEL SECURITY;
ALTER TABLE public.operator_login_challenges ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.operator_login_challenges FORCE ROW LEVEL SECURITY;
ALTER TABLE public.operator_sessions ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.operator_sessions FORCE ROW LEVEL SECURITY;
ALTER TABLE public.operator_audit_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.operator_audit_events FORCE ROW LEVEL SECURITY;
GRANT SELECT, INSERT, UPDATE ON public.platform_operators TO platform_identity_writer;
GRANT SELECT, INSERT, UPDATE, DELETE ON public.operator_login_challenges, public.operator_sessions TO platform_identity_writer;
GRANT INSERT ON public.operator_audit_events TO platform_identity_writer;
CREATE POLICY identity_store ON public.platform_operators TO platform_identity_writer USING (true) WITH CHECK (true);
CREATE POLICY identity_store ON public.operator_login_challenges TO platform_identity_writer USING (true) WITH CHECK (true);
CREATE POLICY identity_store ON public.operator_sessions TO platform_identity_writer USING (true) WITH CHECK (true);
CREATE POLICY append_audit ON public.operator_audit_events FOR INSERT TO platform_identity_writer WITH CHECK (true);

-- Create the functions as their final owner: migration-role default ACLs
-- must not give other logins access to the operator capabilities.
GRANT CREATE ON SCHEMA public TO platform_identity_writer;
GRANT platform_identity_writer TO CURRENT_USER WITH SET TRUE, INHERIT TRUE;
SELECT set_config('app.portal_migration_role', current_setting('role'), true);
SET LOCAL ROLE platform_identity_writer;

-- Acquire operator then session, holding both locks to transaction end. Check
-- the database clock after lock waits; an unlocked precheck never authorizes.
CREATE FUNCTION public.authorize_operator(bearer text) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER STRICT SET search_path = pg_catalog, pg_temp AS $$
DECLARE
    digest bytea := sha256(convert_to(bearer, 'UTF8'));
    actor uuid;
    valid_until timestamptz;
BEGIN
    SELECT o.id INTO actor FROM public.operator_sessions s
        JOIN public.platform_operators o ON o.id = s.operator_id
        WHERE s.token_hash = digest AND o.revoked_at IS NULL FOR SHARE OF o;
    IF NOT FOUND THEN RETURN NULL; END IF;
    SELECT s.expires_at INTO valid_until FROM public.operator_sessions s
        WHERE s.token_hash = digest AND s.operator_id = actor FOR SHARE;
    IF valid_until > clock_timestamp() THEN RETURN actor; END IF;
    RETURN NULL;
END;
$$;

-- NULL = regenerate (even a superseded, unexpired code must not be reissued).
-- FALSE = unknown or revoked; no mailbox sign-in can provision an operator.
CREATE FUNCTION public.issue_operator_code(mailbox text, tag bytea) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER STRICT SET search_path = pg_catalog, pg_temp AS $$
DECLARE target uuid;
BEGIN
    SELECT o.id INTO target FROM public.platform_operators o
        WHERE o.email = mailbox AND o.revoked_at IS NULL FOR UPDATE;
    IF NOT FOUND THEN RETURN false; END IF;
    DELETE FROM public.operator_login_challenges WHERE operator_id = target AND expires_at <= clock_timestamp();
    IF EXISTS (SELECT FROM public.operator_login_challenges WHERE operator_id = target AND code_mac = tag) THEN
        RETURN NULL;
    END IF;
    UPDATE public.operator_login_challenges SET consumed = true WHERE operator_id = target AND NOT consumed;
    INSERT INTO public.operator_login_challenges(operator_id, code_mac) VALUES (target, tag);
    RETURN true;
END;
$$;

CREATE FUNCTION public.consume_operator_code(mailbox text, tag bytea, digest bytea) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER STRICT SET search_path = pg_catalog, pg_temp AS $$
DECLARE target uuid;
BEGIN
    SELECT o.id INTO target FROM public.platform_operators o
        WHERE o.email = mailbox AND o.revoked_at IS NULL FOR UPDATE;
    IF NOT FOUND THEN RETURN false; END IF;
    UPDATE public.operator_login_challenges SET consumed = true
        WHERE operator_id = target AND code_mac = tag AND NOT consumed AND expires_at > clock_timestamp();
    IF NOT FOUND THEN RETURN false; END IF;
    DELETE FROM public.operator_sessions WHERE operator_id = target AND expires_at <= clock_timestamp();
    INSERT INTO public.operator_sessions(operator_id, token_hash) VALUES (target, digest);
    RETURN true;
END;
$$;

CREATE FUNCTION public.current_platform_operator(bearer text)
RETURNS TABLE (id uuid, email text, created_at timestamptz)
LANGUAGE sql SECURITY DEFINER STRICT SET search_path = pg_catalog, pg_temp AS $$
    SELECT o.id, o.email, o.created_at FROM public.platform_operators o
        WHERE o.id = (SELECT public.authorize_operator(bearer));
$$;

CREATE FUNCTION public.logout_platform_operator(bearer text) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER STRICT SET search_path = pg_catalog, pg_temp AS $$
DECLARE digest bytea := sha256(convert_to(bearer, 'UTF8'));
BEGIN
    -- Do not upgrade a shared session lock: two concurrent logouts would deadlock.
    PERFORM o.id FROM public.operator_sessions s JOIN public.platform_operators o ON o.id = s.operator_id
        WHERE s.token_hash = digest AND o.revoked_at IS NULL FOR SHARE OF o;
    IF NOT FOUND THEN RETURN false; END IF;
    DELETE FROM public.operator_sessions WHERE token_hash = digest AND expires_at > clock_timestamp();
    RETURN FOUND;
END;
$$;

CREATE FUNCTION public.append_operator_audit(bearer text, event_action text, resource text, target uuid,
                                             organization uuid, correlation uuid, why text, version_reviewed bigint) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE actor uuid := public.authorize_operator(bearer);
BEGIN
    IF actor IS NULL THEN RAISE EXCEPTION 'inactive operator' USING ERRCODE = 'OP401'; END IF;
    INSERT INTO public.operator_audit_events(operator_id, action, resource_type, target_id, organization_id, correlation_id, reason, reviewed_version)
        VALUES (actor, event_action, resource, target, organization, correlation, why, version_reviewed);
END;
$$;

-- Bootstrap, provisioning and revocation take the same directory lock FIRST.
-- No ordinary request takes it; the final-operator test and opposing revokes
-- are serialized before either actor/session lock is acquired.
CREATE FUNCTION public.bootstrap_platform_operator(mailbox text, why text) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
    target uuid;
    normalized text := lower(btrim(mailbox));
BEGIN
    PERFORM pg_advisory_xact_lock(61210, 1);
    IF EXISTS (SELECT FROM public.platform_operators) THEN
        RAISE EXCEPTION 'operator directory is not empty' USING ERRCODE = 'OP409';
    END IF;
    -- psql bypasses the API mailbox parser. Accept unquoted ASCII dot-atoms
    -- with DNS-label domains only; a malformed bootstrap mailbox locks out the installation.
    IF normalized IS NULL OR octet_length(normalized) > 254 OR length(split_part(normalized, '@', 1)) > 64
        OR normalized COLLATE "C" !~ '^[a-z0-9!#$%&''*+/=?^_`{|}~-]+(\.[a-z0-9!#$%&''*+/=?^_`{|}~-]+)*@[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?(\.[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?)*$' THEN
        RAISE EXCEPTION 'invalid bootstrap mailbox' USING ERRCODE = 'OP400';
    END IF;
    INSERT INTO public.platform_operators(email) VALUES (normalized) RETURNING id INTO target;
    -- No prior operator exists. The first operator is the bootstrap principal;
    -- the distinct action records that provisioning used the installation-owner credential.
    INSERT INTO public.operator_audit_events(operator_id, action, resource_type, target_id, correlation_id, reason)
        VALUES (target, 'operator.bootstrapped', 'operator', target, uuidv7(), btrim(why));
    RETURN target;
END;
$$;

CREATE FUNCTION public.provision_platform_operator(bearer text, mailbox text, correlation uuid, why text) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
    actor uuid;
    target uuid;
BEGIN
    PERFORM pg_advisory_xact_lock(61210, 1);
    -- Lock even an existing active mailbox first: an upsert locks its
    -- conflict row before evaluating the WHERE clause, including a self-target.
    PERFORM o.id FROM public.platform_operators o WHERE o.email = mailbox FOR UPDATE;
    actor := public.authorize_operator(bearer);
    IF actor IS NULL THEN RAISE EXCEPTION 'inactive operator' USING ERRCODE = 'OP401'; END IF;
    INSERT INTO public.platform_operators AS o (email) VALUES (mailbox)
        ON CONFLICT (email) DO UPDATE SET revoked_at = NULL WHERE o.revoked_at IS NOT NULL
        RETURNING o.id INTO target;
    IF NOT FOUND THEN RAISE EXCEPTION 'operator already active' USING ERRCODE = 'OP409'; END IF;
    INSERT INTO public.operator_audit_events(operator_id, action, resource_type, target_id, correlation_id, reason)
        VALUES (actor, 'operator.provisioned', 'operator', target, correlation, why);
END;
$$;

CREATE FUNCTION public.revoke_platform_operator(bearer text, target uuid, correlation uuid, why text) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE
    actor uuid;
    already_revoked boolean;
BEGIN
    PERFORM pg_advisory_xact_lock(61210, 1);
    -- Lock the target before validating/locking the actor's session so even a
    -- self-revoke cannot invert the operator -> session order against logout.
    SELECT o.revoked_at IS NOT NULL INTO already_revoked FROM public.platform_operators o WHERE o.id = target FOR UPDATE;
    actor := public.authorize_operator(bearer);
    IF actor IS NULL THEN RAISE EXCEPTION 'inactive operator' USING ERRCODE = 'OP401'; END IF;
    IF already_revoked IS NULL THEN RAISE EXCEPTION 'operator not found' USING ERRCODE = 'OP404'; END IF;
    IF already_revoked THEN RAISE EXCEPTION 'operator already revoked' USING ERRCODE = 'OP409'; END IF;
    IF NOT EXISTS (SELECT FROM public.platform_operators WHERE id <> target AND revoked_at IS NULL) THEN
        RAISE EXCEPTION 'cannot revoke final operator' USING ERRCODE = 'OP409';
    END IF;
    UPDATE public.platform_operators SET revoked_at = clock_timestamp() WHERE id = target;
    DELETE FROM public.operator_sessions WHERE operator_id = target;
    UPDATE public.operator_login_challenges SET consumed = true WHERE operator_id = target AND NOT consumed;
    INSERT INTO public.operator_audit_events(operator_id, action, resource_type, target_id, correlation_id, reason)
        VALUES (actor, 'operator.revoked', 'operator', target, correlation, why);
END;
$$;

REVOKE ALL ON FUNCTION public.bootstrap_platform_operator(text, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.authorize_operator(text), public.issue_operator_code(text, bytea),
    public.consume_operator_code(text, bytea, bytea), public.current_platform_operator(text), public.logout_platform_operator(text),
    public.append_operator_audit(text, text, text, uuid, uuid, uuid, text, bigint), public.provision_platform_operator(text, text, uuid, text),
    public.revoke_platform_operator(text, uuid, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.authorize_operator(text), public.current_platform_operator(text), public.logout_platform_operator(text),
    public.append_operator_audit(text, text, text, uuid, uuid, uuid, text, bigint), public.provision_platform_operator(text, text, uuid, text),
    public.revoke_platform_operator(text, uuid, uuid, text) TO template_app;
GRANT EXECUTE ON FUNCTION public.issue_operator_code(text, bytea), public.consume_operator_code(text, bytea, bytea)
    TO template_operator_issuer;
GRANT EXECUTE ON FUNCTION public.authorize_operator(text) TO platform_projection_reader;

-- A grant to CURRENT_USER before an ownership transfer follows the new
-- owner. Instead grant to the original migrator after restoring its role.
SELECT set_config('role', current_setting('app.portal_migration_role'), true);
GRANT EXECUTE ON FUNCTION public.bootstrap_platform_operator(text, text) TO CURRENT_USER;
REVOKE platform_identity_writer FROM CURRENT_USER;
REVOKE CREATE ON SCHEMA public FROM platform_identity_writer;
