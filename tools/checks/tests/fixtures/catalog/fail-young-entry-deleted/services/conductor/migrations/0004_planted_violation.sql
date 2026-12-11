CREATE OR REPLACE FUNCTION record_entry_guard() RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF TG_OP = 'DELETE' AND current_user = 'xor_retention' THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'record_entry refuses %', TG_OP;
END;
$$;
