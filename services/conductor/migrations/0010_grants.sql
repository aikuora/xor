-- Grants come from what a project admin approved: one per tool and endpoint it uses, keyed by
-- both, with the values the version that was approved declares for them, the version and its
-- manifest's hash, who approved it and when. A revoked Grant stays as the revocation's own row,
-- marked revoked by its person, and no longer allows anything; approving that use again writes
-- another. Only expanded: earlier Grants keep their tool, endpoint and effect, with no values, and
-- a project may still hold one Grant per tool, only now one per endpoint too. Relaxing the key
-- removes nothing any earlier row or query needs.
ALTER TABLE tool_grant
    ADD COLUMN id uuid NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN version_id uuid,
    ADD COLUMN manifest_hash bytea,
    ADD COLUMN host text,
    ADD COLUMN credential text,
    ADD COLUMN facts jsonb,
    ADD COLUMN approved_by uuid,
    ADD COLUMN approved_at timestamptz,
    ADD COLUMN revoked_by uuid,
    ADD COLUMN revoked_at timestamptz;

ALTER TABLE tool_grant DROP CONSTRAINT tool_grant_pkey;
ALTER TABLE tool_grant ADD PRIMARY KEY (project_id, id);
CREATE UNIQUE INDEX tool_grant_live ON tool_grant (project_id, tool, connector, endpoint)
    WHERE revoked_at IS NULL;

GRANT INSERT ON tool_grant TO xor_conductor;
GRANT UPDATE (method, path, effect, version_id, manifest_hash, host, credential, facts,
              approved_by, approved_at, revoked_by, revoked_at) ON tool_grant TO xor_conductor;
