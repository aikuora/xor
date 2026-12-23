-- Every signed request that opened, or tried to open, a credential, by its `jti`, so the same
-- request never opens one twice. A row is kept only while its request could still pass a check:
-- each opening first deletes its project's rows past that moment.
CREATE TABLE spent_request (
    project_id uuid NOT NULL,
    jti uuid NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (project_id, jti)
);

ALTER TABLE spent_request ENABLE ROW LEVEL SECURITY;
ALTER TABLE spent_request FORCE ROW LEVEL SECURITY;

CREATE POLICY spent_request_isolation ON spent_request
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, DELETE ON spent_request TO xor_vault;
