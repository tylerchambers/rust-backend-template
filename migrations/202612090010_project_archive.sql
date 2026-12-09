-- Projects and their search rows are removed only by the organization FK cascade.
REVOKE DELETE ON projects, project_index FROM template_app;

DROP INDEX projects_page;
CREATE INDEX projects_page ON projects (organization_id, archived, id);
DROP INDEX project_index_tenant;
CREATE INDEX project_index_tenant ON project_index (organization_id, archived, project_id);
