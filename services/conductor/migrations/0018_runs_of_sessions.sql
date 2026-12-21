-- A run may be started by a session's step, which names it once; a run no one's session started has
-- neither. A run now makes several calls, each asked for while it runs, so a new run names no
-- endpoint: those columns stay for the runs that named one. Only relaxed and added.
ALTER TABLE run
    ADD COLUMN session_id uuid,
    ADD COLUMN session_step text,
    ALTER COLUMN connector DROP NOT NULL,
    ALTER COLUMN endpoint DROP NOT NULL,
    ALTER COLUMN method DROP NOT NULL,
    ALTER COLUMN path DROP NOT NULL;

-- One run per step of a session.
CREATE UNIQUE INDEX run_session_step ON run (project_id, session_id, session_step);

-- A call a revocation refused is recorded once, however often its run asks for it again, now that a
-- run's call is refused by the call route before the record sees it.
CREATE UNIQUE INDEX record_entry_refused_call
    ON record_entry (project_id, run_id, revocation_id, sequence)
    WHERE kind = 'call.refused';
