-- The end-to-end fixture's project and its one Grant: `add_note` creates a note through the
-- `notes` connector, a write, so every call waits for approval. Run as the superuser, after the
-- migrations, and again on every start without effect.
INSERT INTO tool_grant (project_id, tool, connector, endpoint, method, path, effect)
VALUES ('0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01', 'add_note', 'notes', 'create', 'POST', '/notes', 'write')
ON CONFLICT DO NOTHING;
