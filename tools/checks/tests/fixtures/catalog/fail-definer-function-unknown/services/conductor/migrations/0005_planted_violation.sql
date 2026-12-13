CREATE FUNCTION count_notes() RETURNS bigint
LANGUAGE sql
SECURITY DEFINER
AS $$
    SELECT count(*) FROM public.project_note;
$$;
