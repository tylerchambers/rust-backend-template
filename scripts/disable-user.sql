\set ON_ERROR_STOP on
BEGIN;
SET LOCAL lock_timeout = '5s';
SET LOCAL search_path = pg_catalog;

-- Exactly one row is required by \gset. Lock it before sessions, as login does.
SELECT id AS target FROM public.users WHERE id = :'user_id'::uuid FOR UPDATE \gset

UPDATE public.users SET disabled = true WHERE id = :'target' AND NOT disabled;
WITH revoked AS (
    UPDATE public.sessions SET revoked_at = clock_timestamp()
    WHERE user_id = :'target' AND revoked_at IS NULL
    RETURNING 1
)
SELECT count(*) AS revoked_sessions FROM revoked \gset

COMMIT;
\echo Disabled account :target (newly revoked sessions: :revoked_sessions)
