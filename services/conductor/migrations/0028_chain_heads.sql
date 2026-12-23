-- Each project's entries are numbered in the order they commit, with no gap: every append takes
-- its project's next `seq` from the project's chain head, whose row it then holds until it
-- commits. A head is made by its project's first append, so none is written here.
CREATE TABLE chain_head (
    project_id uuid PRIMARY KEY,
    seq bigint NOT NULL
);

ALTER TABLE chain_head ENABLE ROW LEVEL SECURITY;
ALTER TABLE chain_head FORCE ROW LEVEL SECURITY;

CREATE POLICY chain_head_isolation ON chain_head
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, UPDATE ON chain_head TO xor_conductor;

-- An entry names its `seq`, the operator that made it when an operator did, and the version it is
-- about. Only added: no entry is rewritten, since the record refuses every update, so entries
-- recorded before keep no `seq` and their project's head starts after them. The check holds every
-- new entry to its `seq` without reading the old ones, and is never validated.
ALTER TABLE record_entry
    ADD COLUMN seq bigint,
    ADD COLUMN operator_id uuid,
    ADD COLUMN version_id uuid,
    ADD CONSTRAINT record_entry_seq CHECK (seq IS NOT NULL) NOT VALID;

CREATE UNIQUE INDEX record_entry_chain ON record_entry (project_id, seq);
