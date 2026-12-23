-- The engine's event feed: every numbered record entry copied once, after it commits, as an event
-- without content, which gets its place in the whole engine (`position`) as it is written. Only
-- one writer copies at a time, so positions commit in the order they were given, and each
-- project's events take them in `seq` order. The table holds many projects' events, so its rows
-- are isolated by the operator that runs each project: an operator reads every project it runs and
-- no other.
CREATE TABLE event (
    position bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_id uuid NOT NULL,
    seq bigint NOT NULL,
    operator_id uuid NOT NULL,
    body jsonb NOT NULL,
    fed_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (project_id, seq)
);

ALTER TABLE event ENABLE ROW LEVEL SECURITY;
ALTER TABLE event FORCE ROW LEVEL SECURITY;

CREATE POLICY event_operator ON event
    USING (operator_id = current_setting('xor.operator_id', true)::uuid)
    WITH CHECK (operator_id = current_setting('xor.operator_id', true)::uuid);

GRANT SELECT, INSERT ON event TO xor_conductor;

-- An operator reads its events by position, and retention finds the newest one fed before its
-- cutoff.
CREATE INDEX event_of_operator ON event (operator_id, position);
CREATE INDEX event_fed ON event (fed_at);

-- Each project's place in the feed: the last `seq` copied, moved only by the writer in that
-- project's transaction, and the highest `seq` retention deleted, below which a reader of the
-- project is told its cursor is gone.
CREATE TABLE feed_head (
    project_id uuid PRIMARY KEY,
    seq bigint NOT NULL,
    floor_seq bigint NOT NULL DEFAULT 0
);

ALTER TABLE feed_head ENABLE ROW LEVEL SECURITY;
ALTER TABLE feed_head FORCE ROW LEVEL SECURITY;

CREATE POLICY feed_head_isolation ON feed_head
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, UPDATE (seq) ON feed_head TO xor_conductor;

-- The engine's floor: the highest position retention deleted, 0 at first, below which a reader of
-- the whole engine is told its cursor is gone. It is no project's, so only conductor reaches it,
-- and its one row is written here, before its policy applies.
CREATE TABLE feed_floor (
    position bigint NOT NULL
);

INSERT INTO feed_floor (position) VALUES (0);

ALTER TABLE feed_floor ENABLE ROW LEVEL SECURITY;
ALTER TABLE feed_floor FORCE ROW LEVEL SECURITY;

CREATE POLICY feed_floor_conductor_only ON feed_floor
    TO xor_conductor
    USING (true)
    WITH CHECK (true);

GRANT SELECT, UPDATE ON feed_floor TO xor_conductor;

-- Which projects have entries not yet in the feed: those whose chain head is ahead of their place
-- in it. It reads across every project, so it runs as xor_work, which reads only `project_id` and
-- `seq` of both heads through policies of its own, and only conductor calls it.
CREATE POLICY chain_head_work ON chain_head
    FOR SELECT
    TO xor_work
    USING (true);

CREATE POLICY feed_head_work ON feed_head
    FOR SELECT
    TO xor_work
    USING (true);

GRANT SELECT (project_id, seq) ON chain_head, feed_head TO xor_work;

CREATE FUNCTION projects_to_feed() RETURNS SETOF uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT c.project_id FROM public.chain_head c
    LEFT JOIN public.feed_head f ON f.project_id = c.project_id
    WHERE c.seq > coalesce(f.seq, 0);
$$;

ALTER FUNCTION projects_to_feed() OWNER TO xor_work;
REVOKE EXECUTE ON FUNCTION projects_to_feed() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION projects_to_feed() TO xor_conductor;

-- Retention: deletes the events fed before `cutoff`, every operator's, with every event of a
-- lower position, so what is kept is always every event above the highest position deleted;
-- raises each project's `floor_seq` to the highest `seq` it deleted there; and returns only how
-- many it deleted and the highest position, which conductor raises the engine's floor to in the
-- same transaction. It runs as the tables' owner, which reads and deletes events and raises
-- floors only through policies of its own, and only conductor calls it.
CREATE POLICY event_expiry ON event
    FOR SELECT
    TO xor_migrator
    USING (true);

CREATE POLICY event_expiry_delete ON event
    FOR DELETE
    TO xor_migrator
    USING (true);

CREATE POLICY feed_head_expiry ON feed_head
    FOR SELECT
    TO xor_migrator
    USING (true);

CREATE POLICY feed_head_expiry_update ON feed_head
    FOR UPDATE
    TO xor_migrator
    USING (true)
    WITH CHECK (true);

CREATE FUNCTION expire_events(cutoff timestamptz) RETURNS TABLE (expired bigint, highest bigint)
LANGUAGE sql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    WITH cut AS (
        SELECT max(position) AS position FROM public.event WHERE fed_at < cutoff
    ), gone AS (
        DELETE FROM public.event WHERE position <= (SELECT position FROM cut)
        RETURNING project_id, seq, position
    ), floors AS (
        UPDATE public.feed_head h SET floor_seq = g.seq
        FROM (SELECT project_id, max(seq) AS seq FROM gone GROUP BY project_id) g
        WHERE h.project_id = g.project_id AND h.floor_seq < g.seq
        RETURNING h.project_id
    )
    SELECT count(*), coalesce(max(position), 0) FROM gone;
$$;

REVOKE EXECUTE ON FUNCTION expire_events(timestamptz) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION expire_events(timestamptz) TO xor_conductor;
