-- Immutable registrations retain audience even after organization deletion.
CREATE TABLE federation_connections (
    id text PRIMARY KEY CHECK (octet_length(id) BETWEEN 1 AND 128),
    namespace text NOT NULL CHECK (octet_length(namespace) BETWEEN 1 AND 1024),
    organization_id uuid,
    UNIQUE (id, namespace), UNIQUE (id, organization_id)
);
GRANT SELECT, INSERT ON federation_connections TO template_app;

-- Account erasure tombstones users. Removing this anchor cascades even to
-- bindings of invitees who never acquired a membership in the tenant.
CREATE TABLE federation_accounts (user_id uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE);
GRANT SELECT, INSERT, DELETE ON federation_accounts TO template_app;
CREATE FUNCTION forget_federated_account() RETURNS trigger LANGUAGE plpgsql SET search_path=pg_catalog AS $$
BEGIN
    DELETE FROM public.federation_accounts WHERE user_id=NEW.id;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION forget_federated_account() FROM PUBLIC;
CREATE TRIGGER forget_federation AFTER UPDATE OF email ON users FOR EACH ROW
    WHEN (NEW.email IS NULL AND OLD.email IS NOT NULL) EXECUTE FUNCTION forget_federated_account();
CREATE TABLE public_identity_links (
    id uuid PRIMARY KEY DEFAULT uuidv7(), user_id uuid NOT NULL REFERENCES federation_accounts ON DELETE CASCADE,
    connection_id text NOT NULL, namespace text NOT NULL, subject text NOT NULL CHECK(octet_length(subject) BETWEEN 1 AND 512),
    label text CHECK(octet_length(label)<=512), FOREIGN KEY(connection_id,namespace) REFERENCES federation_connections(id,namespace),
    UNIQUE(namespace,subject), UNIQUE(user_id,connection_id)
);
GRANT SELECT,INSERT,DELETE ON public_identity_links TO template_app;

-- Historical provenance, not SET NULL foreign keys: unlink/reset/deletion
-- must never transform a restricted or provider session into a mailbox session.
ALTER TABLE sessions ADD COLUMN work_organization_id uuid, ADD COLUMN public_link_id uuid,
    ADD CHECK (num_nonnulls(work_organization_id,public_link_id)<=1), ADD UNIQUE (id,user_id);
CREATE INDEX sessions_public_link ON sessions(public_link_id) WHERE public_link_id IS NOT NULL;
CREATE FUNCTION retire_public_identity_sessions() RETURNS trigger LANGUAGE plpgsql SET search_path=pg_catalog AS $$
BEGIN
    UPDATE public.sessions SET revoked_at=clock_timestamp() WHERE public_link_id=OLD.id AND revoked_at IS NULL;
    RETURN OLD;
END $$;
REVOKE ALL ON FUNCTION retire_public_identity_sessions() FROM PUBLIC;
CREATE TRIGGER retire_link_sessions BEFORE DELETE ON public_identity_links FOR EACH ROW EXECUTE FUNCTION retire_public_identity_sessions();

CREATE TABLE organization_sso_policies (
    organization_id uuid PRIMARY KEY REFERENCES organizations ON DELETE CASCADE,
    connection_id text NOT NULL, FOREIGN KEY(connection_id,organization_id) REFERENCES federation_connections(id,organization_id)
);
CREATE TABLE work_bindings (
    id uuid PRIMARY KEY DEFAULT uuidv7(), organization_id uuid NOT NULL REFERENCES organizations ON DELETE CASCADE,
    connection_id text NOT NULL, user_id uuid NOT NULL REFERENCES federation_accounts ON DELETE CASCADE,
    namespace text NOT NULL, subject text NOT NULL CHECK(octet_length(subject) BETWEEN 1 AND 512),
    FOREIGN KEY(connection_id,organization_id) REFERENCES federation_connections(id,organization_id),
    FOREIGN KEY(connection_id,namespace) REFERENCES federation_connections(id,namespace),
    UNIQUE(organization_id,connection_id,user_id), UNIQUE(organization_id,connection_id,subject),
    UNIQUE(id,user_id,organization_id,connection_id)
);
CREATE INDEX work_bindings_account ON work_bindings(user_id);
CREATE TABLE session_work_proofs (
    session_id uuid NOT NULL, organization_id uuid NOT NULL, connection_id text NOT NULL, binding_id uuid NOT NULL,
    user_id uuid NOT NULL, proved_at timestamptz NOT NULL DEFAULT clock_timestamp(), expires_at timestamptz NOT NULL,
    tested boolean NOT NULL DEFAULT false, CHECK(expires_at <= proved_at + interval '8 hours'),
    PRIMARY KEY(session_id,organization_id,connection_id),
    FOREIGN KEY(session_id,user_id) REFERENCES sessions(id,user_id) ON DELETE CASCADE,
    FOREIGN KEY(binding_id,user_id,organization_id,connection_id) REFERENCES work_bindings(id,user_id,organization_id,connection_id) ON DELETE CASCADE
);
CREATE INDEX session_work_proofs_binding ON session_work_proofs(binding_id);
DO $$ DECLARE t text; BEGIN
    FOREACH t IN ARRAY ARRAY['organization_sso_policies','work_bindings','session_work_proofs'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY',t);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY',t);
        EXECUTE format('CREATE POLICY tenant ON %I USING (organization_id=nullif(current_setting(''app.organization_id'',true),'''')::uuid)',t);
    END LOOP;
END $$;
GRANT SELECT,INSERT,UPDATE,DELETE ON organization_sso_policies,session_work_proofs TO template_app;
GRANT SELECT,INSERT,DELETE ON work_bindings TO template_app;
CREATE FUNCTION forget_member_work_proofs() RETURNS trigger LANGUAGE plpgsql SET search_path=pg_catalog SET app.organization_id='' AS $$
BEGIN
    PERFORM set_config('app.organization_id',OLD.organization_id::text,true);
    DELETE FROM public.session_work_proofs WHERE organization_id=OLD.organization_id AND user_id=OLD.user_id;
    RETURN OLD;
END $$;
REVOKE ALL ON FUNCTION forget_member_work_proofs() FROM PUBLIC;
CREATE TRIGGER forget_member_proofs AFTER DELETE ON memberships FOR EACH ROW EXECUTE FUNCTION forget_member_work_proofs();

CREATE TABLE pending_federation_links (
    id uuid PRIMARY KEY DEFAULT uuidv7(), browser_hash bytea NOT NULL CHECK(octet_length(browser_hash)=32),
    connection_id text NOT NULL REFERENCES federation_connections, subject text NOT NULL CHECK(octet_length(subject) BETWEEN 1 AND 512),
    label text CHECK(octet_length(label)<=512), expires_at timestamptz NOT NULL DEFAULT clock_timestamp()+interval '10 minutes'
);
CREATE INDEX pending_federation_expiry ON pending_federation_links(expires_at);
-- Only consumption of this exact ordinary magic link or code can bind a
-- purpose to the resulting session. Another login has a different immutable ID.
CREATE TABLE federation_mailbox_intents (
    challenge_hash bytea PRIMARY KEY REFERENCES magic_links(token_hash) ON DELETE CASCADE,
    purpose text NOT NULL CHECK(purpose IN ('pending','link','disconnect','enroll','test')),
    target text NOT NULL, expected_user uuid REFERENCES users, session_id uuid REFERENCES sessions ON DELETE CASCADE,
    browser_hash bytea NOT NULL CHECK(octet_length(browser_hash)=32),
    expires_at timestamptz NOT NULL DEFAULT clock_timestamp()+interval '10 minutes',
    CHECK(expected_user IS NOT NULL OR purpose='pending')
);
CREATE INDEX federation_mailbox_session ON federation_mailbox_intents(session_id);
GRANT SELECT,INSERT,DELETE ON pending_federation_links TO template_app;
GRANT SELECT,INSERT,UPDATE,DELETE ON federation_mailbox_intents TO template_app;
CREATE TABLE federation_audit (
    id uuid PRIMARY KEY DEFAULT uuidv7(), connection_id text NOT NULL REFERENCES federation_connections,
    action text NOT NULL CHECK(action IN ('signed_in','pending','linked','unlocked','enrolled','tested','disconnected','required','disabled','reset','recovered')),
    organization_id uuid, user_id uuid, target_user_id uuid, correlation_id uuid NOT NULL,
    occurred_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
GRANT INSERT ON federation_audit TO template_app;
