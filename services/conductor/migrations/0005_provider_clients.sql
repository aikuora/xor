-- Each trusted provider's client: the platform's client id there, the ticket issued to seal its
-- client secret for the project's key, and whether vault stores that secret. Only added columns,
-- so a provider trusted before has no client id, no ticket and no stored secret. conductor changes
-- only the ticket and the stored mark, never the issuer or the client id, which are set only when
-- the project is made.
ALTER TABLE trusted_provider
    ADD COLUMN client_id text,
    ADD COLUMN secret_ticket uuid,
    ADD COLUMN client_secret_stored boolean NOT NULL DEFAULT false;

GRANT UPDATE (secret_ticket, client_secret_stored) ON trusted_provider TO xor_conductor;
