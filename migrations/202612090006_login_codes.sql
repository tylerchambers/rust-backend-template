-- Link-only credentials cannot be converted into challenges. Users can request
-- a new email; existing sessions are unaffected.
DELETE FROM magic_links;
ALTER TABLE magic_links ADD COLUMN code_mac bytea NOT NULL CHECK (octet_length(code_mac) = 32);
CREATE UNIQUE INDEX magic_links_one_current ON magic_links(email) WHERE consumed_at IS NULL;
