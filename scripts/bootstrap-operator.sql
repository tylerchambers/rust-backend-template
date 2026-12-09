\set ON_ERROR_STOP on
BEGIN;
SET LOCAL lock_timeout = '5s';
SELECT public.bootstrap_platform_operator(:'email', :'reason') AS operator_id \gset
COMMIT;
\echo Provisioned initial platform operator :operator_id
