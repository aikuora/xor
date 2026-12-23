-- The engine serves no page and keeps no cookie session: every sign-in is a governance client's,
-- and every act is asked with a governance token. The session's table and the columns that named
-- a session go. Sign-ins and acts made before keep their rows, which nothing reads any more, so
-- the checks hold every new row without reading the old ones, and are never validated.
ALTER TABLE sign_in
    DROP CONSTRAINT sign_in_act,
    DROP COLUMN session_id,
    ADD CONSTRAINT sign_in_act CHECK ((purpose = 'reauthenticate') = (act_id IS NOT NULL)),
    ADD CONSTRAINT sign_in_by_client CHECK (client_id IS NOT NULL) NOT VALID;

ALTER TABLE act
    DROP CONSTRAINT act_asker,
    DROP COLUMN session_id,
    ADD CONSTRAINT act_asker CHECK (governance_token_id IS NOT NULL) NOT VALID;

DROP TABLE console_session;
