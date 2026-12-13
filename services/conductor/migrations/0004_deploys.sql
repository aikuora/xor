-- Each version a builder deploys: its bundle, then the manifest its build read and that text's hash,
-- or why it was refused, and the changes it makes that wait for a tenant admin.
CREATE TABLE version (
    project_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    number integer NOT NULL CHECK (number > 0),
    state text NOT NULL CHECK (state IN ('building', 'active', 'refused')),
    bundle text NOT NULL,
    manifest text,
    manifest_hash bytea,
    refusal text,
    changes jsonb,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, number)
);

ALTER TABLE version ENABLE ROW LEVEL SECURITY;
ALTER TABLE version FORCE ROW LEVEL SECURITY;

CREATE POLICY version_isolation ON version
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);

GRANT SELECT, INSERT ON version TO xor_conductor;
GRANT UPDATE (state, manifest, manifest_hash, refusal, changes) ON version TO xor_conductor;

-- Which projects have work waiting, so sandbox starts a process for each: a queued run or a version
-- building. It reads across every project, so it runs as xor_work, which reads only `project_id` and
-- `state` of the rows with work through policies of its own, and only conductor calls it.
CREATE POLICY run_work ON run
    FOR SELECT
    TO xor_work
    USING (state = 'queued');

CREATE POLICY version_work ON version
    FOR SELECT
    TO xor_work
    USING (state = 'building');

GRANT SELECT (project_id, state) ON run, version TO xor_work;

CREATE FUNCTION projects_with_work() RETURNS SETOF uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT project_id FROM public.run WHERE state = 'queued'
    UNION
    SELECT project_id FROM public.version WHERE state = 'building';
$$;

ALTER FUNCTION projects_with_work() OWNER TO xor_work;
REVOKE EXECUTE ON FUNCTION projects_with_work() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION projects_with_work() TO xor_conductor;
