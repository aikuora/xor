-- What a project's tool may call, and whether that call reads or writes: the Grant a tenant admin
-- approved. Every table carries its project and is isolated by forced row-level security.
CREATE TABLE tool_grant (
    project_id uuid NOT NULL,
    tool text NOT NULL,
    connector text NOT NULL,
    method text NOT NULL,
    path text NOT NULL,
    effect text NOT NULL CHECK (effect IN ('read', 'write')),
    PRIMARY KEY (project_id, tool)
);

ALTER TABLE tool_grant ENABLE ROW LEVEL SECURITY;
ALTER TABLE tool_grant FORCE ROW LEVEL SECURITY;

CREATE POLICY tool_grant_isolation ON tool_grant
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT ON tool_grant TO xor_conductor;

-- One run of a tool call: what was asked, the exact call the Grant allows it, and how it ended.
CREATE TABLE run (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    tool text NOT NULL,
    input jsonb NOT NULL,
    connector text NOT NULL,
    method text NOT NULL,
    path text NOT NULL,
    state text NOT NULL CHECK (state IN ('waiting', 'queued', 'running', 'succeeded', 'failed')),
    output text,
    startup_micros bigint,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, id)
);

ALTER TABLE run ENABLE ROW LEVEL SECURITY;
ALTER TABLE run FORCE ROW LEVEL SECURITY;

CREATE POLICY run_isolation ON run
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, UPDATE ON run TO xor_conductor;

-- A request for approval of one exact effect: the tool and the input it would run with.
CREATE TABLE approval (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    run_id uuid NOT NULL,
    effect jsonb NOT NULL,
    state text NOT NULL CHECK (state IN ('pending', 'approved')),
    answered_at timestamptz,
    PRIMARY KEY (project_id, id)
);

ALTER TABLE approval ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval FORCE ROW LEVEL SECURITY;

CREATE POLICY approval_isolation ON approval
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, UPDATE ON approval TO xor_conductor;

-- The record: entries are only appended to, until their retention period expires; content lives
-- apart, so a privacy erasure removes it without touching the entry.
CREATE TABLE record_content (
    project_id uuid NOT NULL,
    id bigint GENERATED ALWAYS AS IDENTITY,
    body text NOT NULL,
    PRIMARY KEY (project_id, id)
);

ALTER TABLE record_content ENABLE ROW LEVEL SECURITY;
ALTER TABLE record_content FORCE ROW LEVEL SECURITY;

CREATE POLICY record_content_isolation ON record_content
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON record_content TO xor_conductor;
GRANT SELECT, DELETE ON record_content TO xor_retention;

CREATE TABLE record_entry (
    project_id uuid NOT NULL,
    id bigint GENERATED ALWAYS AS IDENTITY,
    recorded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    run_id uuid NOT NULL,
    kind text NOT NULL,
    connector text,
    method text,
    path text,
    outcome text,
    content_id bigint,
    PRIMARY KEY (project_id, id)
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

CREATE FUNCTION erase_record_content(content_id bigint) RETURNS void
LANGUAGE sql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    DELETE FROM public.record_content WHERE id = content_id;
$$;

REVOKE EXECUTE ON FUNCTION erase_record_content(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION erase_record_content(bigint) TO xor_conductor;
