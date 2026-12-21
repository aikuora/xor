-- A second work function, named in the catalog beside the first, that anyone may execute.
CREATE FUNCTION projects_with_drafts() RETURNS SETOF uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT DISTINCT project_id FROM public.project_note;
$$;

ALTER FUNCTION projects_with_drafts() OWNER TO xor_work;
GRANT EXECUTE ON FUNCTION projects_with_drafts() TO PUBLIC;
