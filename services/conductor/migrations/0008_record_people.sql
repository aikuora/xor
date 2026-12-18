-- The record also keeps what happens outside a run, such as a refused sign-in to console, which
-- names the issuer and the subject the provider vouched for. Only expanded: earlier entries keep
-- their run and have no issuer or subject.
ALTER TABLE record_entry ALTER COLUMN run_id DROP NOT NULL;

ALTER TABLE record_entry
    ADD COLUMN issuer text,
    ADD COLUMN subject text;

-- Refused sign-ins are counted per issuer and subject over a recent period.
CREATE INDEX record_entry_people ON record_entry (project_id, kind, issuer, subject, recorded_at)
    WHERE issuer IS NOT NULL;
