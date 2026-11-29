-- Grant minimal River runtime privileges without widening application table grants.
-- Keep River schema migrations themselves under the official migrator.
GRANT SELECT,INSERT,UPDATE,DELETE ON river_job,river_queue,river_leader,river_notification TO template_app;
GRANT SELECT ON river_migration TO template_app;
GRANT USAGE,SELECT ON ALL SEQUENCES IN SCHEMA public TO template_app;
