DROP TRIGGER record_entry_guard_rows ON record_entry;

CREATE TRIGGER record_entry_guard_deletes
    BEFORE DELETE ON record_entry
    FOR EACH ROW EXECUTE FUNCTION record_entry_guard();

GRANT UPDATE ON record_entry TO xor_retention;
