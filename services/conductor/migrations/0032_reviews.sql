-- A deploy credential may name the person it deploys for, whom the operator states by issuer and
-- subject, or no one, as a deploy from CI does. Each version keeps the credential it was uploaded
-- with and that person, so who deployed it is read from the version and never changes. Only
-- added: earlier credentials and versions name no one.
ALTER TABLE deploy_credential
    ADD COLUMN person_id uuid,
    ADD CONSTRAINT deploy_credential_person
        FOREIGN KEY (project_id, person_id) REFERENCES person (project_id, id);

ALTER TABLE version
    ADD COLUMN deployed_by uuid,
    ADD COLUMN deploy_credential_id uuid,
    ADD CONSTRAINT version_deployed_by
        FOREIGN KEY (project_id, deployed_by) REFERENCES person (project_id, id),
    ADD CONSTRAINT version_deploy_credential
        FOREIGN KEY (project_id, deploy_credential_id) REFERENCES deploy_credential (project_id, id);

-- Turning the review setting on or off is an act about the value it sets.
ALTER TABLE act
    DROP CONSTRAINT act_kind_check,
    ADD CONSTRAINT act_kind_check CHECK (kind IN ('approve_changes', 'enter_credential',
                                                  'revoke_credential', 'add_app', 'remove_app',
                                                  'set_review')),
    ADD COLUMN review_required boolean,
    ADD CONSTRAINT act_review CHECK ((kind = 'set_review') = (review_required IS NOT NULL));

-- A project's review setting: while it is required, a version's changes wait for a project admin
-- other than the person who deployed it, and those of a version whose deploy names no one for two
-- different project admins. A project without a row does not require it. Approving changes and
-- changing the setting each hold the project's review, a lock of its own, so they never
-- interleave, even before the row exists.
CREATE TABLE project_review (
    project_id uuid PRIMARY KEY,
    required boolean NOT NULL,
    set_by uuid NOT NULL,
    set_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (project_id, set_by) REFERENCES person (project_id, id)
);

ALTER TABLE project_review ENABLE ROW LEVEL SECURITY;
ALTER TABLE project_review FORCE ROW LEVEL SECURITY;

CREATE POLICY project_review_isolation ON project_review
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON project_review TO xor_conductor;
GRANT UPDATE (required, set_by, set_at) ON project_review TO xor_conductor;

-- The first approval of a version's changes that did not pass them: by a project admin, of a
-- version whose deploy named no one, while the setting was required. One per version and
-- manifest, so a newer version needs its own; a second project admin's approval passes them.
CREATE TABLE changes_review (
    project_id uuid NOT NULL,
    version_id uuid NOT NULL,
    manifest_hash bytea NOT NULL,
    person_id uuid NOT NULL,
    reviewed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, version_id, manifest_hash),
    FOREIGN KEY (project_id, version_id) REFERENCES version (project_id, id),
    FOREIGN KEY (project_id, person_id) REFERENCES person (project_id, id)
);

ALTER TABLE changes_review ENABLE ROW LEVEL SECURITY;
ALTER TABLE changes_review FORCE ROW LEVEL SECURITY;

CREATE POLICY changes_review_isolation ON changes_review
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON changes_review TO xor_conductor;

-- The review's refusals count against the refusals of the person refused, beside their refused
-- tool calls, approvals, session requests and calls, so the index those are counted with names
-- their kinds too. Only an index is replaced.
DROP INDEX record_entry_refusals;

CREATE INDEX record_entry_refusals ON record_entry (project_id, person_id, recorded_at)
    WHERE kind IN ('approval.refused', 'tool_call.refused', 'session.refused',
                   'external_call.refused', 'changes.refused', 'review.refused');
