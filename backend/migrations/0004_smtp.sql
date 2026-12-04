-- Outgoing mail server. A single row (id = 1), edited by admins in Settings.
-- The password is encrypted with the app's secret key (see crypto.rs) and is
-- never sent back to the browser.
CREATE TABLE smtp_settings (
    id                 INTEGER PRIMARY KEY CHECK (id = 1),
    enabled            INTEGER NOT NULL DEFAULT 0,
    host               TEXT    NOT NULL DEFAULT '',
    port               INTEGER NOT NULL DEFAULT 587,
    tls_mode           TEXT    NOT NULL DEFAULT 'starttls' CHECK (tls_mode IN ('none', 'starttls', 'tls')),
    username           TEXT,
    password_enc       TEXT,                 -- base64(nonce || ciphertext), NULL when unset
    from_address       TEXT    NOT NULL DEFAULT '',
    from_name          TEXT,
    updated_at         TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO smtp_settings (id) VALUES (1);
