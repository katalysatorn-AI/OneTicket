-- Instance-wide settings that don't belong to one feature's table.
--
-- Encryption at rest (db.rs, encryption.rs): new installs start encrypted.
-- An existing unencrypted database asks an admin, on sign-in, whether to
-- encrypt it ('ask'), until they choose "Don't ask again" ('never').
-- encryption_requested is set by "Encrypt now": OneTicket restarts and
-- encrypts the database on start, then clears it.
CREATE TABLE app_settings (
    id                   INTEGER PRIMARY KEY CHECK (id = 1),
    encryption_prompt    TEXT    NOT NULL DEFAULT 'ask' CHECK (encryption_prompt IN ('ask', 'never')),
    encryption_requested INTEGER NOT NULL DEFAULT 0
);
INSERT INTO app_settings (id) VALUES (1);
