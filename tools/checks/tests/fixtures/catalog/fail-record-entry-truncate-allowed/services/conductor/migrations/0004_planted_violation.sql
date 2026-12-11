DROP TRIGGER record_entry_guard_truncate ON record_entry;

GRANT TRUNCATE ON record_entry TO xor_retention;
