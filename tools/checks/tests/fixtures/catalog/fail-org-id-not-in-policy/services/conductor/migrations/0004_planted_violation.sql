DROP POLICY organization_member_isolation ON organization_member;

CREATE POLICY organization_member_project_only ON organization_member
    USING (project_id = current_setting('xor.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('xor.project_id', true)::uuid);
