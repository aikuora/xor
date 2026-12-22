-- End users, whom an app's token exchange keeps as people: the moment until which every token of a
-- person stops, their platform tokens and the provider tokens they could trade. A sign-out sets it
-- from the database's clock; a person who never signed out keeps `-infinity`.
ALTER TABLE person ADD COLUMN tokens_after timestamptz NOT NULL DEFAULT '-infinity';

GRANT UPDATE (tokens_after) ON person TO xor_conductor;
