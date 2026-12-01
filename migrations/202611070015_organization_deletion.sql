-- An audit event records the historical tenant UUID even after deletion.
-- Keep the tenant RLS policy and the runtime's SELECT/INSERT-only privileges.
ALTER TABLE audit_events DROP CONSTRAINT audit_events_organization_id_fkey;
-- A stale tenant context must not read historical records or append new ones
-- for a deleted tenant. Maintenance can still inspect the original audit rows.
CREATE POLICY live_organization ON audit_events AS RESTRICTIVE
    USING (EXISTS (SELECT 1 FROM organizations WHERE id = audit_events.organization_id))
    WITH CHECK (EXISTS (SELECT 1 FROM organizations WHERE id = audit_events.organization_id));

ALTER TABLE memberships DROP CONSTRAINT memberships_organization_id_fkey,
    ADD FOREIGN KEY (organization_id) REFERENCES organizations(id) ON DELETE CASCADE;
ALTER TABLE invitations DROP CONSTRAINT invitations_organization_id_fkey,
    ADD FOREIGN KEY (organization_id) REFERENCES organizations(id) ON DELETE CASCADE;
ALTER TABLE projects DROP CONSTRAINT projects_organization_id_fkey,
    ADD FOREIGN KEY (organization_id) REFERENCES organizations(id) ON DELETE CASCADE;
-- project_index already cascades from projects.
