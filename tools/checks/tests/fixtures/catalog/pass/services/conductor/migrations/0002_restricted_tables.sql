-- No project can read these tables: each is reachable only by the role of the unit that uses it.
CREATE TABLE operator_credential (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    sealed_value bytea NOT NULL
);

ALTER TABLE operator_credential ENABLE ROW LEVEL SECURITY;
ALTER TABLE operator_credential FORCE ROW LEVEL SECURITY;

CREATE POLICY operator_credential_vault_only ON operator_credential
    TO xor_vault
    USING (true)
    WITH CHECK (true);

GRANT SELECT, INSERT ON operator_credential TO xor_vault;

CREATE TABLE seal (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    chain_head bytea NOT NULL,
    sealed_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE seal ENABLE ROW LEVEL SECURITY;
ALTER TABLE seal FORCE ROW LEVEL SECURITY;

CREATE POLICY seal_conductor_only ON seal
    TO xor_conductor
    USING (true)
    WITH CHECK (true);

GRANT SELECT, INSERT ON seal TO xor_conductor;
