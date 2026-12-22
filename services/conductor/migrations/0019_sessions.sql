-- An app's session with an agent, by the agent's name: where it stands (`idle` between turns,
-- `working` while a turn goes on, `waiting` while its turn waits for a run), the sequence of its
-- latest event, and its latest turn: its number, the tools it offers, fixed when it is first taken
-- up, the model step it asks and whether that step's text was shown, the step whose run ended,
-- when it began and how long it waited for runs. A working turn is taken once `lease_until` passed:
-- queued at `-infinity`, or at the time a model call's outcome can no longer come. A replica holds
-- it under a lease (`held`): `lease` grows each time one takes it, fencing every write of an earlier
-- holder, and a turn taken while still held was abandoned, counted in `abandoned`.
CREATE TABLE session (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    agent text NOT NULL,
    state text NOT NULL DEFAULT 'idle' CHECK (state IN ('idle', 'working', 'waiting')),
    last_seq bigint NOT NULL DEFAULT 0 CHECK (last_seq >= 0),
    turn integer NOT NULL DEFAULT 0 CHECK (turn >= 0),
    offered jsonb,
    model_step text,
    shown boolean NOT NULL DEFAULT false,
    run_ended text,
    lease bigint NOT NULL DEFAULT 0,
    held boolean NOT NULL DEFAULT false,
    lease_until timestamptz NOT NULL DEFAULT '-infinity',
    abandoned integer NOT NULL DEFAULT 0,
    turn_began timestamptz,
    released_at timestamptz,
    waited interval NOT NULL DEFAULT '0',
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, id)
);

ALTER TABLE session ENABLE ROW LEVEL SECURITY;
ALTER TABLE session FORCE ROW LEVEL SECURITY;

CREATE POLICY session_isolation ON session
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, UPDATE ON session TO xor_conductor;

-- A project's recent sessions, newest first.
CREATE INDEX session_recent ON session (project_id, created_at DESC);

-- A session's durable events, its content: `seq` from 1 without gaps, taken from the session's
-- `last_seq` in the transaction that keeps the event, the turn it belongs to, its kind and members,
-- and a unique origin, so a turn taken up again never keeps an event twice.
CREATE TABLE session_event (
    project_id uuid NOT NULL,
    session_id uuid NOT NULL,
    seq bigint NOT NULL CHECK (seq > 0),
    turn integer NOT NULL,
    kind text NOT NULL CHECK (kind IN ('message', 'answer', 'attempt_dropped', 'tool_call',
                                       'tool_waiting', 'tool_result', 'turn_ended')),
    body jsonb NOT NULL,
    origin text NOT NULL,
    at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, session_id, seq),
    UNIQUE (project_id, session_id, origin)
);

ALTER TABLE session_event ENABLE ROW LEVEL SECURITY;
ALTER TABLE session_event FORCE ROW LEVEL SECURITY;

CREATE POLICY session_event_isolation ON session_event
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON session_event TO xor_conductor;

-- Which projects have a session whose turn is working, so a replica looks there for a turn queued
-- or abandoned. It reads across every project, so it runs as xor_work, which reads only
-- `project_id` and `state` of working sessions through a policy of its own, and only conductor
-- calls it.
CREATE POLICY session_work ON session
    FOR SELECT
    TO xor_work
    USING (state = 'working');

GRANT SELECT (project_id, state) ON session TO xor_work;

CREATE FUNCTION projects_with_turns() RETURNS SETOF uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT DISTINCT project_id FROM public.session WHERE state = 'working';
$$;

ALTER FUNCTION projects_with_turns() OWNER TO xor_work;
REVOKE EXECUTE ON FUNCTION projects_with_turns() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION projects_with_turns() TO xor_conductor;
