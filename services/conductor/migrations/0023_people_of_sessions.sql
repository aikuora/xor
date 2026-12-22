-- The person each session and each run acts for. Only added columns: sessions and runs made before
-- name no person, so no one reads or continues them.

-- The person who started a session, the only one who reads or continues it.
ALTER TABLE session
    ADD COLUMN person_id uuid,
    ADD FOREIGN KEY (project_id, person_id) REFERENCES person (project_id, id);

-- The person a run acts for: who asked for its tool call, or the person of the session whose step
-- asked for it.
ALTER TABLE run
    ADD COLUMN person_id uuid,
    ADD FOREIGN KEY (project_id, person_id) REFERENCES person (project_id, id);
