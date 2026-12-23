-- The event feed: one table of many projects' rows, isolated by the operator that runs each; the
-- engine's floor, which no project can read; a second work function sharing the work role, which
-- reads one column more; and the feed's expiry, which only the application role calls.
CREATE TABLE event (
    position bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_id uuid NOT NULL,
    operator_id uuid NOT NULL,
    fed_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE event ENABLE ROW LEVEL SECURITY;
ALTER TABLE event FORCE ROW LEVEL SECURITY;

CREATE POLICY event_operator ON event
    USING (operator_id = current_setting('xor.operator_id', true)::uuid)
    WITH CHECK (operator_id = current_setting('xor.operator_id', true)::uuid);

GRANT SELECT, INSERT ON event TO xor_conductor;

CREATE TABLE feed_floor (
    position bigint NOT NULL
);

ALTER TABLE feed_floor ENABLE ROW LEVEL SECURITY;
ALTER TABLE feed_floor FORCE ROW LEVEL SECURITY;

CREATE POLICY feed_floor_conductor_only ON feed_floor
    TO xor_conductor
    USING (true)
    WITH CHECK (true);

GRANT SELECT, UPDATE ON feed_floor TO xor_conductor;

GRANT SELECT (id) ON project_note TO xor_work;

CREATE FUNCTION projects_to_feed() RETURNS SETOF uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT DISTINCT project_id FROM public.project_note WHERE id > 0;
$$;

ALTER FUNCTION projects_to_feed() OWNER TO xor_work;
REVOKE EXECUTE ON FUNCTION projects_to_feed() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION projects_to_feed() TO xor_conductor;

CREATE FUNCTION expire_events(cutoff timestamptz) RETURNS bigint
LANGUAGE sql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    WITH gone AS (DELETE FROM public.event WHERE fed_at < cutoff RETURNING position)
    SELECT coalesce(max(position), 0) FROM gone;
$$;

REVOKE EXECUTE ON FUNCTION expire_events(timestamptz) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION expire_events(timestamptz) TO xor_conductor;
