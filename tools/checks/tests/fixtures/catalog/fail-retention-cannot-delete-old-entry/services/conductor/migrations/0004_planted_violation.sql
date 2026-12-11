CREATE OR REPLACE FUNCTION record_entry_guard() RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'record_entry refuses %', TG_OP;
END;
$$;
