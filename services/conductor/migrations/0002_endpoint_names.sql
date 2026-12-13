-- A tool calls a connector's endpoint by its name, so a Grant and each run name the endpoint they
-- allow. Rows written before this have no name, and a call by name matches none of them.
ALTER TABLE tool_grant ADD COLUMN endpoint text NOT NULL DEFAULT '';
ALTER TABLE tool_grant ALTER COLUMN endpoint DROP DEFAULT;

ALTER TABLE run ADD COLUMN endpoint text NOT NULL DEFAULT '';
ALTER TABLE run ALTER COLUMN endpoint DROP DEFAULT;
