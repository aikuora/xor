-- The end-to-end fixture's project, its one Grant and its connector's credential: `add_note`
-- creates a note through the `notes` connector, a write, so every call waits for approval, and
-- `notes` has a live credential, whose key `vault` reads from its configuration. Neither was
-- approved or entered by anyone through console: the Grant keeps no values, so it applies while the
-- project has no version, and the credential names no one who entered it. Run as the superuser,
-- after the migrations, and again on every start without effect.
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
