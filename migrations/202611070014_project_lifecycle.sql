CREATE FUNCTION reject_archived_project_rename() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
    RAISE EXCEPTION 'an archived project must be restored before renaming'
        USING ERRCODE = '23514', CONSTRAINT = 'projects_archived_name';
END $$;
CREATE TRIGGER projects_archived_name BEFORE UPDATE OF name ON projects
    FOR EACH ROW WHEN (OLD.archived AND NEW.name IS DISTINCT FROM OLD.name)
    EXECUTE FUNCTION reject_archived_project_rename();

-- SQLx runs the migration in one transaction. The owning migration role
-- needs visibility across tenants only for this backfill; the DDL locks
-- last through restoration of FORCE RLS and commit.
ALTER TABLE projects NO FORCE ROW LEVEL SECURITY;
ALTER TABLE project_index NO FORCE ROW LEVEL SECURITY;
-- Store the folded key: lower(name) itself is not leakproof, so an expression
-- index cannot supply the name range to the runtime role under FORCE RLS.
ALTER TABLE project_index
    ADD COLUMN archived boolean NOT NULL DEFAULT false,
    ADD COLUMN search_name text COLLATE "C" GENERATED ALWAYS AS (lower(name)) STORED,
    ADD CHECK (length(name) BETWEEN 1 AND 120);
-- Reconcile pre-existing projects, including fixtures created without change jobs.
INSERT INTO project_index(organization_id, project_id, name, version, archived)
    SELECT organization_id, id, name, version, archived FROM projects
    ON CONFLICT (project_id) DO UPDATE SET name = EXCLUDED.name,
        version = EXCLUDED.version, archived = EXCLUDED.archived;
ALTER TABLE project_index FORCE ROW LEVEL SECURITY;
ALTER TABLE projects FORCE ROW LEVEL SECURITY;
CREATE INDEX project_index_name_prefix ON project_index (organization_id, search_name);
