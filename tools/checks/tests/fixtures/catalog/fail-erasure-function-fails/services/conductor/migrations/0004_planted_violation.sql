CREATE OR REPLACE FUNCTION erase_record_content(content_id bigint) RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
BEGIN
    RAISE EXCEPTION 'erasure of content % is disabled', content_id;
END;
$$;
