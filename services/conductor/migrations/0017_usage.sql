-- What each answered model call consumed, by meter and kind, as its provider reported it: one row
-- per outcome entry, meter and kind, so a unit is never counted twice, and none for a kind the
-- provider did not report. Quantities are kept as reported and priced when read. Rows are only
-- added, in the transaction of their outcome entry.
CREATE TABLE usage (
    project_id uuid NOT NULL,
    entry_id bigint NOT NULL,
    meter text NOT NULL CHECK (meter IN ('model_tokens')),
    kind text NOT NULL CHECK (kind IN ('input', 'output', 'cache_read', 'cache_write', 'reasoning')),
    quantity bigint NOT NULL CHECK (quantity > 0),
    recorded_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, entry_id, meter, kind)
);

ALTER TABLE usage ENABLE ROW LEVEL SECURITY;
ALTER TABLE usage FORCE ROW LEVEL SECURITY;

CREATE POLICY usage_isolation ON usage
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON usage TO xor_conductor;
