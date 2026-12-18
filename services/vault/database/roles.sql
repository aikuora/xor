-- The database and roles of vault, created by whoever runs PostgreSQL before the first migration:
-- vault keeps its data in a database of its own, which its migrator owns and runs the migrations
-- in, and the application connects as a role that owns nothing and cannot bypass row-level
-- security. The passwords are for a local database that lives only while it runs.
CREATE ROLE xor_vault_migrator LOGIN PASSWORD 'xor_vault_migrator';
CREATE ROLE xor_vault LOGIN PASSWORD 'xor_vault' NOSUPERUSER NOBYPASSRLS;
CREATE DATABASE vault OWNER xor_vault_migrator;
