-- A model call is recorded before it leaves, and its outcome once, each entry naming the session,
-- its session step, the agent, the provider by its declared name and kind, and the model; the
-- outcome names why the answer ended. An external call names its sequence within its run. Only
-- added: earlier entries have none of them.
ALTER TABLE record_entry
    ADD COLUMN session_id uuid,
    ADD COLUMN session_step text,
    ADD COLUMN agent text,
    ADD COLUMN provider text,
    ADD COLUMN provider_kind text,
    ADD COLUMN model text,
    ADD COLUMN sequence integer,
    ADD COLUMN finish text;

-- One model call per session step, and at most one outcome of it: answered, failed or uncertain.
CREATE UNIQUE INDEX record_entry_model_call ON record_entry (project_id, session_id, session_step)
    WHERE kind = 'model_call';

CREATE UNIQUE INDEX record_entry_model_outcome ON record_entry (project_id, session_id, session_step)
    WHERE kind IN ('model_call.answered', 'model_call.failed', 'model_call.uncertain');

-- One external call per sequence of its run.
CREATE UNIQUE INDEX record_entry_call_sequence ON record_entry (project_id, run_id, sequence)
    WHERE kind = 'external_call';

-- A model key's revocation waits on the calls recorded through its provider's name and kind.
CREATE INDEX record_entry_model_calls ON record_entry (project_id, provider, provider_kind)
    WHERE kind = 'model_call';
