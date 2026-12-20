-- The role an invitation names is called project admin. The stored value and its check move to
-- that name; the earlier migration keeps the old one, since an applied migration never changes.
-- Row-level security is lifted for the owner only inside this migration's transaction, so the
-- rows of every project move, and forced again before it ends.
ALTER TABLE invitation DROP CONSTRAINT invitation_role_check;
ALTER TABLE invitation NO FORCE ROW LEVEL SECURITY;
UPDATE invitation SET role = 'project_admin' WHERE role = 'tenant_admin';
ALTER TABLE invitation FORCE ROW LEVEL SECURITY;
ALTER TABLE invitation ADD CONSTRAINT invitation_role_check CHECK (role IN ('project_admin'));
