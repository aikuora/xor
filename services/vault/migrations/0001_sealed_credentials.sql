-- A project's key pair for sealing: one per project, made on first ask. Its private key is kept only
-- wrapped by the master key, as the key service's ciphertext.
CREATE TABLE project_key (
    project_id uuid PRIMARY KEY,
    key_id uuid NOT NULL DEFAULT gen_random_uuid(),
    public_key bytea NOT NULL CHECK (octet_length(public_key) = 32),
    wrapped_private_key text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (project_id, key_id)
);

ALTER TABLE project_key ENABLE ROW LEVEL SECURITY;
ALTER TABLE project_key FORCE ROW LEVEL SECURITY;

CREATE POLICY project_key_isolation ON project_key
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON project_key TO xor_vault;

-- A credential sealed for its project's key, for one purpose and name: a connector's credential by
-- the connector's name, or an OIDC client secret by its issuer. Only the sealed bytes are kept;
-- storing another replaces it by a deletion and an insertion.
CREATE TABLE sealed_credential (
    project_id uuid NOT NULL,
    purpose text NOT NULL CHECK (purpose IN ('connector', 'oidc-client')),
    name text NOT NULL,
    key_id uuid NOT NULL,
    ticket uuid NOT NULL,
    enc bytea NOT NULL,
    ciphertext bytea NOT NULL,
    stored_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, purpose, name),
    FOREIGN KEY (project_id, key_id) REFERENCES project_key (project_id, key_id)
);

ALTER TABLE sealed_credential ENABLE ROW LEVEL SECURITY;
ALTER TABLE sealed_credential FORCE ROW LEVEL SECURITY;

CREATE POLICY sealed_credential_isolation ON sealed_credential
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, DELETE ON sealed_credential TO xor_vault;

-- Every ticket a stored credential carried, kept after the credential is deleted, so the same
-- sealed bytes are never accepted twice.
CREATE TABLE spent_ticket (
    project_id uuid NOT NULL,
    ticket uuid NOT NULL,
    spent_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, ticket)
);

ALTER TABLE spent_ticket ENABLE ROW LEVEL SECURITY;
ALTER TABLE spent_ticket FORCE ROW LEVEL SECURITY;

CREATE POLICY spent_ticket_isolation ON spent_ticket
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON spent_ticket TO xor_vault;
