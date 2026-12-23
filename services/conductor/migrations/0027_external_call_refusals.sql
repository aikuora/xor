-- A run's call refused for a reason no revocation caused counts against the refusals of the person
-- the run acts for, beside their refused tool calls, approvals and session requests, so the
-- index those refusals are counted with names its kind too. Only an index is replaced.
DROP INDEX record_entry_refusals;

CREATE INDEX record_entry_refusals ON record_entry (project_id, person_id, recorded_at)
    WHERE kind IN ('approval.refused', 'tool_call.refused', 'session.refused',
                   'external_call.refused');
