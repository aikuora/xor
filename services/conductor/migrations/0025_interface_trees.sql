-- An approval of a step's exact effect names the person who answers it, the person its run acts
-- for, and when it expires; once answered, it names who answered, with which node of which version
-- of its tree. It is approved, rejected, expired past its lifetime, or cancelled when a revocation
-- fails its run. An approval opened before people answered approvals names none, and is answered
-- by its run's person. Only widened and added.
ALTER TABLE approval
    DROP CONSTRAINT approval_state_check,
    ADD CONSTRAINT approval_state_check CHECK (
        state IN ('pending', 'approved', 'rejected', 'expired', 'cancelled')
    ),
    ADD COLUMN person_id uuid,
    ADD COLUMN expires_at timestamptz,
    ADD COLUMN answered_by uuid,
    ADD COLUMN tree_version integer CHECK (tree_version > 0),
    ADD COLUMN node text;

-- An approval pending before was shown in no tree, so no answer names one; it expires a day from
-- now, the lifetime an approval has unless the operator sets another, and its run's person is the
-- one who answers it.
ALTER TABLE approval NO FORCE ROW LEVEL SECURITY;
ALTER TABLE run NO FORCE ROW LEVEL SECURITY;
UPDATE approval SET
    expires_at = now() + interval '24 hours',
    person_id = (
        SELECT run.person_id FROM run
        WHERE run.project_id = approval.project_id AND run.id = approval.run_id
    )
WHERE state = 'pending';
ALTER TABLE run FORCE ROW LEVEL SECURITY;
ALTER TABLE approval FORCE ROW LEVEL SECURITY;

-- A run whose step was rejected, or whose approval expired, ends so, and so does the step.
ALTER TABLE run
    DROP CONSTRAINT run_state_check,
    ADD CONSTRAINT run_state_check CHECK (
        state IN ('waiting', 'queued', 'running', 'succeeded', 'failed', 'diverged', 'rejected',
                  'expired')
    );

ALTER TABLE step
    DROP CONSTRAINT step_state_check,
    ADD CONSTRAINT step_state_check CHECK (
        state IN ('allowed', 'waiting', 'sent', 'answered', 'uncertain', 'rejected', 'expired')
    );

-- Each tree an approval was shown in, with its version, from 1, and its nodes as the JSON text
-- the person was shown, kept as written, so a fact's value is the very text that leaves; and the
-- session that showed it, when one did. A tree is never changed: another version is another row.
CREATE TABLE interface_tree (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    approval_id uuid NOT NULL,
    version integer NOT NULL CHECK (version > 0),
    root text NOT NULL,
    session_id uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, approval_id, version),
    FOREIGN KEY (project_id, approval_id) REFERENCES approval (project_id, id)
);

ALTER TABLE interface_tree ENABLE ROW LEVEL SECURITY;
ALTER TABLE interface_tree FORCE ROW LEVEL SECURITY;

CREATE POLICY interface_tree_isolation ON interface_tree
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON interface_tree TO xor_conductor;

-- The record names the person who asked, and, for an approval and the call it let out, the person
-- who approved it, with the version of the tree and the node they answered with. Only added:
-- earlier entries name none.
ALTER TABLE record_entry
    ADD COLUMN asked_by uuid,
    ADD COLUMN approved_by uuid,
    ADD COLUMN tree_version integer,
    ADD COLUMN node text;

-- Refusals are counted per person over a recent period.
CREATE INDEX record_entry_refusals ON record_entry (project_id, person_id, recorded_at)
    WHERE kind IN ('approval.refused', 'tool_call.refused', 'session.refused');

-- Which projects have an approval pending, so the sweep expires those past their lifetime. It
-- reads across every project, so it runs as xor_work, which reads only `project_id` and `state` of
-- pending approvals through a policy of its own, and only conductor calls it.
CREATE POLICY approval_work ON approval
    FOR SELECT
    TO xor_work
    USING (state = 'pending');

GRANT SELECT (project_id, state) ON approval TO xor_work;

CREATE FUNCTION projects_with_approvals() RETURNS SETOF uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT DISTINCT project_id FROM public.approval WHERE state = 'pending';
$$;

ALTER FUNCTION projects_with_approvals() OWNER TO xor_work;
REVOKE EXECUTE ON FUNCTION projects_with_approvals() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION projects_with_approvals() TO xor_conductor;
