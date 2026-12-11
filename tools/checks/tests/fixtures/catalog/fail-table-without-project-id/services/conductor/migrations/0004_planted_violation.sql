CREATE TABLE audit_note (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    body text NOT NULL DEFAULT ''
);

ALTER TABLE audit_note ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_note FORCE ROW LEVEL SECURITY;

CREATE POLICY audit_note_everything ON audit_note
    USING (true)
    WITH CHECK (true);

GRANT SELECT, INSERT ON audit_note TO xor_conductor;
