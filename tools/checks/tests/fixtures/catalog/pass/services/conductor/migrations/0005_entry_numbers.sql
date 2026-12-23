-- Each entry is numbered within its project: the number is held to a value on new entries only,
-- by a check never validated, and unique, so the probes' entries each need one of their own.
ALTER TABLE record_entry
    ADD COLUMN seq bigint,
    ADD CONSTRAINT record_entry_seq CHECK (seq IS NOT NULL) NOT VALID;

CREATE UNIQUE INDEX record_entry_chain ON record_entry (project_id, seq);
