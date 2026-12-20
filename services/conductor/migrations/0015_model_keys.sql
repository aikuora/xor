-- A declared model provider's key is kept as a connector's credential is, never its bytes: by the
-- provider's name, in `connector`, with its purpose and the kind it was entered for. One key is
-- live per purpose and name, whatever its kind, so a provider and a connector may share a name.
-- Every existing row is a connector's, as the default says, and already satisfies the wider index.
ALTER TABLE connector_credential
    ADD COLUMN purpose text NOT NULL DEFAULT 'connector' CHECK (purpose IN ('connector', 'model')),
    ADD COLUMN kind text CHECK (kind IN ('anthropic', 'openai')),
    ADD CONSTRAINT connector_credential_kind CHECK ((purpose = 'model') = (kind IS NOT NULL));

DROP INDEX connector_credential_live;

CREATE UNIQUE INDEX connector_credential_live ON connector_credential (project_id, purpose, connector)
    WHERE revoked_at IS NULL;

-- Entering or revoking a model key is an act about the provider's name, kept in `connector`, and
-- the kind it names. Only added: earlier acts name no kind, and are about a connector.
ALTER TABLE act
    ADD COLUMN provider_kind text CHECK (provider_kind IN ('anthropic', 'openai')),
    ADD CONSTRAINT act_provider_kind CHECK (provider_kind IS NULL OR connector IS NOT NULL);
