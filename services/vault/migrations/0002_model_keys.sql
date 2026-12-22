-- A model key is sealed for one declared model provider: the purpose `model`, the provider's name
-- and its kind. The entry stays one per name, so a key for another kind under the same name
-- replaces it; the kind is kept beside the sealed bytes, which name it, so it opens only for the
-- kind asked. No other purpose names a kind.
ALTER TABLE sealed_credential DROP CONSTRAINT sealed_credential_purpose_check;
ALTER TABLE sealed_credential ADD CONSTRAINT sealed_credential_purpose_check
    CHECK (purpose IN ('connector', 'oidc-client', 'model'));

ALTER TABLE sealed_credential ADD COLUMN kind text CHECK (kind IN ('anthropic', 'openai'));
ALTER TABLE sealed_credential ADD CONSTRAINT sealed_credential_kind_of_model
    CHECK ((purpose = 'model') = (kind IS NOT NULL));
