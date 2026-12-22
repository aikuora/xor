-- The component a version's build kept: its bytes, at most 64 MiB, and their SHA-256, which
-- PostgreSQL computes from them, so the two never disagree. The bytes are stored or replaced only
-- while the version builds; the version becomes active only if they have the SHA-256 its build
-- reported.
CREATE TABLE version_artifact (
    project_id uuid NOT NULL,
    version_id uuid NOT NULL,
    component bytea NOT NULL CHECK (octet_length(component) <= 67108864),
    sha256 bytea NOT NULL GENERATED ALWAYS AS (sha256(component)) STORED,
    stored_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, version_id),
    FOREIGN KEY (project_id, version_id) REFERENCES version (project_id, id)
);

ALTER TABLE version_artifact ENABLE ROW LEVEL SECURITY;
ALTER TABLE version_artifact FORCE ROW LEVEL SECURITY;

CREATE POLICY version_artifact_isolation ON version_artifact
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON version_artifact TO xor_conductor;
GRANT UPDATE (component, stored_at) ON version_artifact TO xor_conductor;

-- A run's version: the project's newest active version when its tool call was asked for, so a run
-- loads that version's component however many versions follow; none for a project with no version.
-- Only added: a run made before keeps the newest version active when it was asked for, as far as
-- the versions' own times tell, and new runs name theirs.
ALTER TABLE run ADD COLUMN version_id uuid;
ALTER TABLE run
    ADD CONSTRAINT run_version FOREIGN KEY (project_id, version_id) REFERENCES version (project_id, id);

ALTER TABLE run NO FORCE ROW LEVEL SECURITY;
ALTER TABLE version NO FORCE ROW LEVEL SECURITY;
UPDATE run SET version_id = (
    SELECT version.id FROM version
    WHERE version.project_id = run.project_id AND version.state = 'active'
      AND version.created_at <= run.created_at
    ORDER BY version.number DESC LIMIT 1
);
ALTER TABLE version FORCE ROW LEVEL SECURITY;
ALTER TABLE run FORCE ROW LEVEL SECURITY;
