-- The end-to-end fixture's project, its one Grant, its connector's credential and the app its end
-- user asks through: `add_note` creates a note through the `notes` connector, a write, so every
-- call waits for approval, and `notes` has a live credential, whose key `vault` reads from its
-- configuration. Neither was approved or entered by anyone through console: the Grant keeps no
-- values, so it applies while the project has no version, and the credential names no one who
-- entered it. The issuer, the app and its secret's SHA-256 come as psql's variables `issuer`, `app`
-- and `app_secret_sha256`. Run as the superuser, after the migrations, and again on every start
-- without effect.
INSERT INTO tool_grant (project_id, tool, connector, endpoint, method, path, effect)
SELECT '0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01', 'add_note', 'notes', 'create', 'POST', '/notes', 'write'
WHERE NOT EXISTS (
    SELECT 1 FROM tool_grant
    WHERE project_id = '0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01' AND tool = 'add_note'
);

INSERT INTO connector_credential (project_id, connector)
SELECT '0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01', 'notes'
WHERE NOT EXISTS (
    SELECT 1 FROM connector_credential
    WHERE project_id = '0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01' AND connector = 'notes'
);

-- The fixture's end user signs in to its app at the local run's Dex, which the fixture's project
-- trusts, and the project lists that app there with its secret's SHA-256, as adding one keeps it.
-- An app names the person who added it: here the seed itself, a person of that issuer no one signs
-- in as, since no provider gives the subject `seed`.
INSERT INTO trusted_provider (project_id, issuer)
SELECT '0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01', :'issuer'
WHERE NOT EXISTS (
    SELECT 1 FROM trusted_provider
    WHERE project_id = '0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01' AND issuer = :'issuer'
);

INSERT INTO person (project_id, id, issuer, subject)
SELECT '0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01', '7f3e2a10-5b4c-4d6e-8f90-1a2b3c4d5e6f', :'issuer', 'seed'
WHERE NOT EXISTS (
    SELECT 1 FROM person
    WHERE project_id = '0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01'
      AND id = '7f3e2a10-5b4c-4d6e-8f90-1a2b3c4d5e6f'
);

INSERT INTO app_client (project_id, issuer, client_id, secret_hash, added_by)
SELECT '0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01', :'issuer', :'app', decode(:'app_secret_sha256', 'hex'),
       '7f3e2a10-5b4c-4d6e-8f90-1a2b3c4d5e6f'
WHERE NOT EXISTS (
    SELECT 1 FROM app_client
    WHERE project_id = '0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01' AND issuer = :'issuer'
      AND client_id = :'app'
);
