-- The roles of conductor's database, created by whoever runs PostgreSQL before the first
-- migration: the owner runs the migrations, the application connects as a role that owns nothing
-- and cannot bypass row-level security, and only the retention job may delete expired entries.
-- The passwords are for a local database that lives only while it runs.
CREATE ROLE xor_migrator LOGIN PASSWORD 'xor_migrator';
CREATE ROLE xor_conductor LOGIN PASSWORD 'xor_conductor' NOSUPERUSER NOBYPASSRLS;
CREATE ROLE xor_retention NOLOGIN NOSUPERUSER NOBYPASSRLS;
GRANT CREATE ON SCHEMA public TO xor_migrator;
