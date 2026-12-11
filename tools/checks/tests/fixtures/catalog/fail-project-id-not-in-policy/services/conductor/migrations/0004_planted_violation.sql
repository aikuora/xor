CREATE TABLE project_tag (project_id uuid NOT NULL, name text NOT NULL);
ALTER TABLE project_tag ENABLE ROW LEVEL SECURITY;
ALTER TABLE project_tag FORCE ROW LEVEL SECURITY;
CREATE POLICY project_tag_everyone ON project_tag USING (true);
