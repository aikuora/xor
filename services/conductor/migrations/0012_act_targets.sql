-- What each act is about: approving names the version and its manifest's hash, so an outdated one
-- is refused; entering and revoking a credential name its connector. Only added columns: acts asked
-- before have none, and none of them can be performed with an effect.
ALTER TABLE act
    ADD COLUMN version_id uuid,
    ADD COLUMN manifest_hash bytea,
    ADD COLUMN connector text;
