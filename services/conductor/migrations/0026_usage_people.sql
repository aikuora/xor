-- Usage names the person who asked for what it meters, and meters each project's executions and
-- compute beside its model tokens: as `executions`, each tool call once, when its run first
-- starts, and each external call once, when it is recorded; as `compute`, each attempt of a run,
-- its time in `sandbox` in milliseconds. Still one row per record entry, meter and kind, each
-- meter with its own kinds. Rows metered before people were known name none. Only widened and
-- added.
ALTER TABLE usage
    ADD COLUMN person_id uuid,
    ADD FOREIGN KEY (project_id, person_id) REFERENCES person (project_id, id),
    DROP CONSTRAINT usage_meter_check,
    DROP CONSTRAINT usage_kind_check,
    ADD CONSTRAINT usage_kind_check CHECK (
        (meter = 'model_tokens'
            AND kind IN ('input', 'output', 'cache_read', 'cache_write', 'reasoning'))
        OR (meter = 'executions' AND kind IN ('tool_call', 'external_call'))
        OR (meter = 'compute' AND kind = 'milliseconds')
    );

-- A period's usage is read by when it was metered.
CREATE INDEX usage_period ON usage (project_id, recorded_at);

-- A run's first start is recorded once, however often it is handed out again, and its tool call
-- is counted with that entry.
CREATE UNIQUE INDEX record_entry_run_started ON record_entry (project_id, run_id)
    WHERE kind = 'run.started';
