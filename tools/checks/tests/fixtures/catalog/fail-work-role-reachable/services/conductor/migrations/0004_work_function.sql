-- Which projects have work waiting. It reads across every project, so it runs as a role that reads
-- only the two columns it needs through a policy of its own, and only the application role calls it.
CREATE POLICY project_note_work ON project_note
    FOR SELECT
    TO xor_work
    USING (body <> '');

GRANT SELECT (project_id, body) ON project_note TO xor_work;

CREATE FUNCTION projects_with_work() RETURNS SETOF uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT DISTINCT project_id FROM public.project_note;
$$;

ALTER FUNCTION projects_with_work() OWNER TO xor_work;
REVOKE EXECUTE ON FUNCTION projects_with_work() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION projects_with_work() TO xor_conductor;
