-- Runs once, on the first start of an empty volume (docker-entrypoint-initdb.d).
-- After pulling this file into an existing setup: `docker compose ... down -v` and up again.
--
-- Row-level security (ADR-0024) is bypassed by superusers and by roles with BYPASSRLS, and the
-- official image makes POSTGRES_USER (aedst) a superuser. So, as in production:
--   aedst      owns the schemas and runs migrations (task migrate, goose, river migrate-up);
--   aedst_app  is what the server connects as (AEDST_DATABASE_URL): no SUPERUSER, no BYPASSRLS,
--              data rights only, so a tenant-scoped table's policies really apply in dev.
-- The password is a local development value, like POSTGRES_PASSWORD above it.
CREATE ROLE aedst_app LOGIN PASSWORD 'aedst_app' NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE;

GRANT CONNECT, TEMPORARY ON DATABASE aedst TO aedst_app;
-- Development processes migrate River's own tables at boot (cmd/server/wire_jobs.go), which needs
-- CREATE in public; module schemas stay owned by aedst.
GRANT USAGE, CREATE ON SCHEMA public TO aedst_app;

-- Everything the owner creates later (each module migration) is usable, never owned, by the app.
ALTER DEFAULT PRIVILEGES FOR ROLE aedst GRANT USAGE ON SCHEMAS TO aedst_app;
ALTER DEFAULT PRIVILEGES FOR ROLE aedst GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO aedst_app;
ALTER DEFAULT PRIVILEGES FOR ROLE aedst GRANT USAGE, SELECT, UPDATE ON SEQUENCES TO aedst_app;
ALTER DEFAULT PRIVILEGES FOR ROLE aedst GRANT EXECUTE ON FUNCTIONS TO aedst_app;
