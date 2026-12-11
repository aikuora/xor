-- Entries are append-only until the retention period expires; content is erased only through the
-- privacy-erasure function or by the retention job.
CREATE TABLE record_entry (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_id uuid NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT now(),
    action text NOT NULL DEFAULT ''
);

ALTER TABLE record_entry ENABLE ROW LEVEL SECURITY;
ALTER TABLE record_entry FORCE ROW LEVEL SECURITY;

CREATE POLICY record_entry_isolation ON record_entry
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

CREATE FUNCTION record_entry_guard() RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF current_user = 'xor_retention' AND OLD.recorded_at < now() - interval '1 year' THEN
            RETURN OLD;
        END IF;
    END IF;
    RAISE EXCEPTION 'record_entry refuses %', TG_OP;
END;
$$;

CREATE TRIGGER record_entry_guard_rows
    BEFORE UPDATE OR DELETE ON record_entry
    FOR EACH ROW EXECUTE FUNCTION record_entry_guard();

CREATE TRIGGER record_entry_guard_truncate
    BEFORE TRUNCATE ON record_entry
    FOR EACH STATEMENT EXECUTE FUNCTION record_entry_guard();

GRANT SELECT, INSERT ON record_entry TO xor_conductor;
GRANT SELECT, DELETE ON record_entry TO xor_retention;

CREATE TABLE record_content (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_id uuid NOT NULL,
    body text NOT NULL DEFAULT ''
);

ALTER TABLE record_content ENABLE ROW LEVEL SECURITY;
ALTER TABLE record_content FORCE ROW LEVEL SECURITY;

CREATE POLICY record_content_isolation ON record_content
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON record_content TO xor_conductor;
GRANT SELECT, DELETE ON record_content TO xor_retention;

CREATE FUNCTION erase_record_content(content_id bigint) RETURNS void
LANGUAGE sql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    DELETE FROM public.record_content WHERE id = content_id;
$$;

REVOKE EXECUTE ON FUNCTION erase_record_content(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION erase_record_content(bigint) TO xor_conductor;
