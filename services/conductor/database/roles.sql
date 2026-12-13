-- The roles of conductor's database, created by whoever runs PostgreSQL before the first
-- migration: the owner runs the migrations, the application connects as a role that owns nothing
-- and cannot bypass row-level security, only the retention job may delete expired entries, and the
-- work role owns the one function that tells which projects have work: the migrator makes it and
-- hands it over, which needs the role's membership and the role's right to create in the schema.
-- The passwords are for a local database that lives only while it runs.
CREATE ROLE xor_migrator LOGIN PASSWORD 'xor_migrator';
CREATE ROLE xor_conductor LOGIN PASSWORD 'xor_conductor' NOSUPERUSER NOBYPASSRLS;
CREATE ROLE xor_retention NOLOGIN NOSUPERUSER NOBYPASSRLS;
GRANT CREATE ON SCHEMA public TO xor_migrator;
CREATE ROLE xor_work NOLOGIN NOSUPERUSER NOBYPASSRLS;
GRANT xor_work TO xor_migrator;
GRANT CREATE ON SCHEMA public TO xor_work;
