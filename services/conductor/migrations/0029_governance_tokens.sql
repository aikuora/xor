-- Governance tokens: a governance client the installer registered sends a person to sign in, gets
-- a one-time code back at its redirect address, and trades it with its PKCE verifier for a
-- short-lived governance token. Each act asked with one is performed only with the code of its own
-- fresh sign-in.

-- A client's sign-in keeps the client, the redirect address it named, its state and its PKCE
-- challenge, all or none. Once the person is admitted, the one-time code sent back is kept as its
-- `sha256()`, for 60 seconds and one use, with the person and when they authenticated. A sign-in
-- that reauthenticates names its act, and the session that asked it unless a client's token did.
ALTER TABLE sign_in
    DROP CONSTRAINT sign_in_check1,
    ADD COLUMN client_id text,
    ADD COLUMN redirect_uri text,
    ADD COLUMN client_state text,
    ADD COLUMN code_challenge text,
    ADD COLUMN code_hash bytea,
    ADD COLUMN code_expires_at timestamptz,
    ADD COLUMN code_used_at timestamptz,
    ADD COLUMN person_id uuid,
    ADD COLUMN auth_time timestamptz,
    ADD CONSTRAINT sign_in_client CHECK (
        (client_id IS NULL) = (redirect_uri IS NULL)
        AND (client_id IS NULL) = (client_state IS NULL)
        AND (client_id IS NULL) = (code_challenge IS NULL)
    ),
    ADD CONSTRAINT sign_in_act CHECK (
        (purpose = 'reauthenticate') = (act_id IS NOT NULL)
        AND (session_id IS NULL OR purpose = 'reauthenticate')
        AND (purpose <> 'reauthenticate' OR (session_id IS NULL) <> (client_id IS NULL))
    ),
    ADD CONSTRAINT sign_in_code CHECK (
        code_hash IS NULL
        OR (client_id IS NOT NULL AND code_expires_at IS NOT NULL AND person_id IS NOT NULL
            AND auth_time IS NOT NULL)
    );

CREATE INDEX sign_in_code_hash ON sign_in (project_id, code_hash) WHERE code_hash IS NOT NULL;

GRANT UPDATE (code_hash, code_expires_at, code_used_at, person_id, auth_time) ON sign_in
    TO xor_conductor;

-- A governance token issued to a client for a person, by its id, the token's `jti`. It holds no
-- token, no provider token and no secret: only whom it names, through which client, when they
-- authenticated, when it was issued and expires, and when a sign-out ended it. Rows that expired
-- over a day ago are deleted as new tokens are issued.
CREATE TABLE governance_token (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    person_id uuid NOT NULL,
    client_id text NOT NULL,
    auth_time timestamptz NOT NULL,
    issued_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    ended_at timestamptz,
    PRIMARY KEY (project_id, id),
    FOREIGN KEY (project_id, person_id) REFERENCES person (project_id, id),
    CHECK (expires_at > issued_at)
);

CREATE INDEX governance_token_person ON governance_token (project_id, person_id)
    WHERE ended_at IS NULL;

ALTER TABLE governance_token ENABLE ROW LEVEL SECURITY;
ALTER TABLE governance_token FORCE ROW LEVEL SECURITY;

CREATE POLICY governance_token_isolation ON governance_token
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, DELETE ON governance_token TO xor_conductor;
GRANT UPDATE (ended_at) ON governance_token TO xor_conductor;

-- An act is asked either in a session or with a governance token, never both.
ALTER TABLE act
    ALTER COLUMN session_id DROP NOT NULL,
    ADD COLUMN governance_token_id uuid,
    ADD CONSTRAINT act_asker CHECK ((session_id IS NULL) <> (governance_token_id IS NULL));
