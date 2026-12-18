-- Whether a live credential is entered for each connector of a project, by its name, so it
-- outlives versions: who entered it and when, and once revoked, who revoked it, when, and when
-- vault deleted it. Never its bytes, which only vault keeps sealed. A connector has at most one
-- live credential; a revoked one stays as the revocation's own row. The walking skeleton's
-- fixture credential, whose key vault reads from its configuration, was entered by no one.
CREATE TABLE connector_credential (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    connector text NOT NULL,
    entered_by uuid,
    entered_at timestamptz NOT NULL DEFAULT now(),
    revoked_by uuid,
    revoked_at timestamptz,
    deleted_at timestamptz,
    PRIMARY KEY (project_id, id),
    CHECK ((revoked_at IS NULL) = (revoked_by IS NULL)),
    CHECK (deleted_at IS NULL OR revoked_at IS NOT NULL)
);

CREATE UNIQUE INDEX connector_credential_live ON connector_credential (project_id, connector)
    WHERE revoked_at IS NULL;

ALTER TABLE connector_credential ENABLE ROW LEVEL SECURITY;
ALTER TABLE connector_credential FORCE ROW LEVEL SECURITY;

CREATE POLICY connector_credential_isolation ON connector_credential
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON connector_credential TO xor_conductor;
GRANT UPDATE (entered_by, entered_at, revoked_by, revoked_at, deleted_at)
    ON connector_credential TO xor_conductor;
