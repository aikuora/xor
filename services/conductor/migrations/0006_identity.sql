-- Who signs in to console, and how: the people a project knows, each sign-in at an OIDC provider
-- while it is under way, console's sessions and the admin acts asked in them. Each secret a
-- browser holds is a random value from `gen_random_uuid()`, kept only as its `sha256()`.

-- A person, known by the issuer that vouched for them and their subject there, always together:
-- the same subject at two issuers is two people.
CREATE TABLE person (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    issuer text NOT NULL,
    subject text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, issuer, subject)
);

ALTER TABLE person ENABLE ROW LEVEL SECURITY;
ALTER TABLE person FORCE ROW LEVEL SECURITY;

CREATE POLICY person_isolation ON person
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON person TO xor_conductor;

-- A sign-in under way, bound to the browser whose sign-in cookie holds the random value whose hash
-- it keeps; used once, and only until it expires. It redeems an invitation, opens a session, or
-- reauthenticates a session's person for one act.
CREATE TABLE sign_in (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    secret_hash bytea NOT NULL,
    issuer text NOT NULL,
    state text NOT NULL,
    nonce text NOT NULL,
    verifier text NOT NULL,
    purpose text NOT NULL CHECK (purpose IN ('redeem', 'sign_in', 'reauthenticate')),
    invitation_id uuid,
    session_id uuid,
    act_id uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    used_at timestamptz,
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, secret_hash),
    CHECK ((purpose = 'redeem') = (invitation_id IS NOT NULL)),
    CHECK ((purpose = 'reauthenticate') = (session_id IS NOT NULL AND act_id IS NOT NULL))
);

ALTER TABLE sign_in ENABLE ROW LEVEL SECURITY;
ALTER TABLE sign_in FORCE ROW LEVEL SECURITY;

CREATE POLICY sign_in_isolation ON sign_in
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, DELETE ON sign_in TO xor_conductor;
GRANT UPDATE (used_at) ON sign_in TO xor_conductor;

-- A person's session in console, for one project, found by the hash of the random value its
-- cookie holds; it keeps the provider's tokens, which the browser never receives, until it expires
-- or is deleted at sign-out.
CREATE TABLE console_session (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    secret_hash bytea NOT NULL,
    person_id uuid NOT NULL,
    id_token text NOT NULL,
    access_token text,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, secret_hash)
);

ALTER TABLE console_session ENABLE ROW LEVEL SECURITY;
ALTER TABLE console_session FORCE ROW LEVEL SECURITY;

CREATE POLICY console_session_isolation ON console_session
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, DELETE ON console_session TO xor_conductor;

-- An admin act a session's person asks for, performed once, only after a sign-in made for it: the
-- moment the provider says the person authenticated in it, and when it was performed. Entering a
-- credential carries the ticket its sealed bytes name.
CREATE TABLE act (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    session_id uuid NOT NULL,
    person_id uuid NOT NULL,
    kind text NOT NULL CHECK (kind IN ('approve_changes', 'enter_credential', 'revoke_credential')),
    ticket uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    auth_time timestamptz,
    performed_at timestamptz,
    PRIMARY KEY (project_id, id),
    CHECK ((kind = 'enter_credential') = (ticket IS NOT NULL))
);

ALTER TABLE act ENABLE ROW LEVEL SECURITY;
ALTER TABLE act FORCE ROW LEVEL SECURITY;

CREATE POLICY act_isolation ON act
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON act TO xor_conductor;
GRANT UPDATE (auth_time, performed_at) ON act TO xor_conductor;
