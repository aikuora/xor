-- Each call a run asks for is a step, saved the first time the run asks for it: its sequence, where
-- it goes, its facts as canonical JSON, whether it was let out at once or waits for an approval,
-- that approval, and where it stands. A replay of the run gets a step's saved answer back, which the
-- record keeps, and a call that differs from the step at its sequence stops the run.
CREATE TABLE step (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    run_id uuid NOT NULL,
    sequence integer NOT NULL CHECK (sequence BETWEEN 1 AND 16),
    connector text NOT NULL,
    endpoint text NOT NULL,
    method text NOT NULL,
    path text NOT NULL,
    facts text NOT NULL,
    decision text NOT NULL CHECK (decision IN ('send', 'wait')),
    approval_id uuid,
    state text NOT NULL CHECK (state IN ('allowed', 'waiting', 'sent', 'answered', 'uncertain')),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, run_id, sequence),
    FOREIGN KEY (project_id, run_id) REFERENCES run (project_id, id)
);

ALTER TABLE step ENABLE ROW LEVEL SECURITY;
ALTER TABLE step FORCE ROW LEVEL SECURITY;

CREATE POLICY step_isolation ON step
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON step TO xor_conductor;
GRANT UPDATE (approval_id, state) ON step TO xor_conductor;

-- A run's attempt ends waiting when a call waits for its approval, and a replayed call that differs
-- from its step ends the run as diverged; a run keeps the time its attempts spent in `sandbox`.
-- Only widened and added.
ALTER TABLE run
    DROP CONSTRAINT run_state_check,
    ADD CONSTRAINT run_state_check CHECK (
        state IN ('waiting', 'queued', 'running', 'succeeded', 'failed', 'diverged')
    ),
    ADD COLUMN run_micros bigint NOT NULL DEFAULT 0 CHECK (run_micros >= 0);

-- An approval now belongs to the step that waits for it, one each; an earlier one belongs to its
-- run alone.
ALTER TABLE approval ADD COLUMN step_id uuid;

CREATE UNIQUE INDEX approval_step ON approval (project_id, step_id);

-- An entry about a run's call names its step: the call recorded before it leaves, and how it ended,
-- at most once. Only added: earlier entries name none.
ALTER TABLE record_entry ADD COLUMN step_id uuid;

CREATE UNIQUE INDEX record_entry_call_outcome ON record_entry (project_id, step_id)
    WHERE kind IN ('external_call.answered', 'external_call.uncertain');
