-- Every row of a project's data carries its project; organization rows also carry their organization.
CREATE TABLE project_note (
    project_id uuid NOT NULL,
    id bigint GENERATED ALWAYS AS IDENTITY,
    body text NOT NULL DEFAULT '',
    PRIMARY KEY (project_id, id)
);

ALTER TABLE project_note ENABLE ROW LEVEL SECURITY;
ALTER TABLE project_note FORCE ROW LEVEL SECURITY;

CREATE POLICY project_note_isolation ON project_note
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, UPDATE, DELETE ON project_note TO xor_conductor;

CREATE TABLE organization_member (
    project_id uuid NOT NULL,
    org_id uuid NOT NULL,
    id bigint GENERATED ALWAYS AS IDENTITY,
    member_name text NOT NULL DEFAULT '',
    PRIMARY KEY (project_id, id)
);

ALTER TABLE organization_member ENABLE ROW LEVEL SECURITY;
ALTER TABLE organization_member FORCE ROW LEVEL SECURITY;

CREATE POLICY organization_member_isolation ON organization_member
    USING (
        project_id = current_setting('xor.project_id', true)::uuid
        AND org_id = current_setting('xor.org_id', true)::uuid
    )
    WITH CHECK (
        project_id = current_setting('xor.project_id', true)::uuid
        AND org_id = current_setting('xor.org_id', true)::uuid
    );

GRANT SELECT, INSERT, UPDATE, DELETE ON organization_member TO xor_conductor;
