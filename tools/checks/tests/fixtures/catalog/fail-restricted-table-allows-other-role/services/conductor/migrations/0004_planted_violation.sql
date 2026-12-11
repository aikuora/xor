DROP POLICY seal_conductor_only ON seal;

CREATE POLICY seal_everyone ON seal
    USING (true)
    WITH CHECK (true);
