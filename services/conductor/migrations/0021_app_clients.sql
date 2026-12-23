-- The apps a project trusts, through which its end users reach it: each an app a trusted provider
-- lists, kept with the SHA-256 of its secret, the person who added it and when. Adding and removing
-- one are a project admin's acts.

-- An app of a trusted provider, by its client id there. Its secret is a random value from
-- `gen_random_uuid()`, kept only as its `sha256()`. Removing the app deletes its row, and adding it
-- again writes a new `added_at`.
CREATE TABLE app_client (
    project_id uuid NOT NULL,
    issuer text NOT NULL,
    client_id text NOT NULL,
    secret_hash bytea NOT NULL,
    added_by uuid NOT NULL,
    added_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, issuer, client_id),
    FOREIGN KEY (project_id, issuer) REFERENCES trusted_provider (project_id, issuer),
    FOREIGN KEY (project_id, added_by) REFERENCES person (project_id, id)
);

-- One project only lists an issuer's app. PostgreSQL enforces a unique index over every project's
-- rows, whatever row-level security lets the role see, so a provider's token one project accepts
-- is accepted by no other, and no function crosses projects to check it.
CREATE UNIQUE INDEX app_client_once ON app_client (issuer, client_id);

ALTER TABLE app_client ENABLE ROW LEVEL SECURITY;
ALTER TABLE app_client FORCE ROW LEVEL SECURITY;

CREATE POLICY app_client_isolation ON app_client
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, DELETE ON app_client TO xor_conductor;

-- Adding and removing an app are acts about its issuer and client id.
ALTER TABLE act
    DROP CONSTRAINT act_kind_check,
    ADD CONSTRAINT act_kind_check CHECK (kind IN ('approve_changes', 'enter_credential',
                                                  'revoke_credential', 'add_app', 'remove_app')),
    ADD COLUMN app_issuer text,
    ADD COLUMN app_client_id text,
    ADD CONSTRAINT act_app CHECK ((app_issuer IS NULL) = (app_client_id IS NULL));
