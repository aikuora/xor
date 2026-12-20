-- A revocation waits only on the calls recorded before its own entry, which is found by the
-- revocation it names.
CREATE INDEX record_entry_revocations ON record_entry (project_id, revocation_id)
    WHERE revocation_id IS NOT NULL;
