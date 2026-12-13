DROP FUNCTION projects_with_work();

CREATE FUNCTION projects_with_work() RETURNS SETOF text
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT body FROM public.project_note;
$$;

ALTER FUNCTION projects_with_work() OWNER TO xor_work;
REVOKE EXECUTE ON FUNCTION projects_with_work() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION projects_with_work() TO xor_conductor;
