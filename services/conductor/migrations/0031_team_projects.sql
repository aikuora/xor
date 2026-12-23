-- A project governed by the builder's team takes its admins from the team issuer's role claim,
-- and never from an invitation; any other takes them from its invitations alone. Which source a
-- project uses is fixed when it is made: conductor may not update a project, so no request it
-- serves moves a project under another source. Every project made before is an invitation one.
ALTER TABLE project ADD COLUMN team boolean NOT NULL DEFAULT false;

-- A team project's admins: each person whose last sign-in at the team issuer carried a role claim
-- naming the project, with when it last did. A sign-in whose claim names the project writes the
-- row or refreshes its time; one whose claim does not deletes it.
CREATE TABLE claimed_admin (
    project_id uuid NOT NULL,
    person_id uuid NOT NULL,
    claimed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, person_id),
    FOREIGN KEY (project_id, person_id) REFERENCES person (project_id, id)
);

ALTER TABLE claimed_admin ENABLE ROW LEVEL SECURITY;
ALTER TABLE claimed_admin FORCE ROW LEVEL SECURITY;

CREATE POLICY claimed_admin_isolation ON claimed_admin
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT, DELETE ON claimed_admin TO xor_conductor;
GRANT UPDATE (claimed_at) ON claimed_admin TO xor_conductor;
