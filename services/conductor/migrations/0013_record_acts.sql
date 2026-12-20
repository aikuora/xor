-- The record names the person who acted, for a redemption, an approval, a credential's entry and
-- each revocation, and the revocation that caused a refusal, with the run refused. Only expanded:
-- earlier entries have neither.
ALTER TABLE record_entry
    ADD COLUMN person_id uuid,
    ADD COLUMN revocation_id uuid;

-- A revocation is confirmed once the calls recorded through its connector have ended or been
-- marked uncertain, so those calls are found by connector.
CREATE INDEX record_entry_calls ON record_entry (project_id, connector, kind)
    WHERE kind IN ('external_call', 'external_call.uncertain');
