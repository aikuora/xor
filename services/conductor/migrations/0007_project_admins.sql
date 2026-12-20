-- A project's admins: each person, by issuer and subject, who redeemed one of its
-- invitations, which a redemption uses up. conductor may only add a row, so no request it serves
-- can change or remove a project admin, and an invitation names at most one.
CREATE TABLE project_admin (
    project_id uuid NOT NULL,
    invitation_id uuid NOT NULL,
    issuer text NOT NULL,
    subject text NOT NULL,
    redeemed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, invitation_id),
    FOREIGN KEY (project_id, invitation_id) REFERENCES invitation (project_id, id)
);

ALTER TABLE project_admin ENABLE ROW LEVEL SECURITY;
ALTER TABLE project_admin FORCE ROW LEVEL SECURITY;

CREATE POLICY project_admin_isolation ON project_admin
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON project_admin TO xor_conductor;
