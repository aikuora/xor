CREATE ROLE note_readers NOLOGIN;
GRANT note_readers TO xor_conductor;
CREATE POLICY project_note_readers ON project_note TO note_readers USING (true);
