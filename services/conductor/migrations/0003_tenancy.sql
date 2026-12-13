-- Who operates the platform: one credential per operator, kept only as its hash. It belongs to no
-- project, so no project can read it: only conductor's application role, through its own policy.
CREATE TABLE operator_credential (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    secret_hash bytea NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE operator_credential ENABLE ROW LEVEL SECURITY;
ALTER TABLE operator_credential FORCE ROW LEVEL SECURITY;

CREATE POLICY operator_credential_conductor_only ON operator_credential
    TO xor_conductor
    USING (true)
    WITH CHECK (true);

GRANT SELECT, INSERT ON operator_credential TO xor_conductor;

-- A project: one tenant, made by an operator.
CREATE TABLE project (
    project_id uuid PRIMARY KEY,
    operator_id uuid NOT NULL,
    name text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE project ENABLE ROW LEVEL SECURITY;
ALTER TABLE project FORCE ROW LEVEL SECURITY;

CREATE POLICY project_isolation ON project
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON project TO xor_conductor;

-- The identity providers a project trusts to sign its people in.
CREATE TABLE trusted_provider (
    project_id uuid NOT NULL,
    issuer text NOT NULL,
    PRIMARY KEY (project_id, issuer)
);

ALTER TABLE trusted_provider ENABLE ROW LEVEL SECURITY;
ALTER TABLE trusted_provider FORCE ROW LEVEL SECURITY;

CREATE POLICY trusted_provider_isolation ON trusted_provider
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON trusted_provider TO xor_conductor;

-- The invitation of a project's first tenant admin, kept only as its token's hash.
CREATE TABLE invitation (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    token_hash bytea NOT NULL,
    role text NOT NULL CHECK (role IN ('tenant_admin')),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, id)
);

ALTER TABLE invitation ENABLE ROW LEVEL SECURITY;
ALTER TABLE invitation FORCE ROW LEVEL SECURITY;

CREATE POLICY invitation_isolation ON invitation
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON invitation TO xor_conductor;

-- A credential that lets a builder deploy one project until it expires, kept only as its hash.
CREATE TABLE deploy_credential (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    secret_hash bytea NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (project_id, id)
);

ALTER TABLE deploy_credential ENABLE ROW LEVEL SECURITY;
ALTER TABLE deploy_credential FORCE ROW LEVEL SECURITY;

CREATE POLICY deploy_credential_isolation ON deploy_credential
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON deploy_credential TO xor_conductor;
