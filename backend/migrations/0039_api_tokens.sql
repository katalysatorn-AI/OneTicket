-- API tokens (tokens.rs): personal tokens act as the user who made them;
-- service tokens act as a service account, a user that can't sign in.

-- Service accounts: made by admins for scripts and integrations. They have
-- no password or SSO identity, so only their tokens act as them; their
-- groups decide what they may do. They aren't contacts and don't count as
-- the active administrator OneTicket must keep.
ALTER TABLE users ADD COLUMN is_service INTEGER NOT NULL DEFAULT 0;

DROP TRIGGER users_contact_created;
CREATE TRIGGER users_contact_created AFTER INSERT ON users
WHEN NOT NEW.is_system AND NOT NEW.is_service
BEGIN
    UPDATE contacts SET user_id = NEW.id
    WHERE user_id IS NULL AND NEW.email IS NOT NULL AND NEW.email != '' AND lower(email) = lower(NEW.email);
    INSERT INTO contacts (name, email, user_id)
    SELECT COALESCE(NULLIF(NEW.display_name, ''), NEW.username),
           CASE WHEN NEW.email IS NOT NULL AND NEW.email != ''
                 AND NOT EXISTS (SELECT 1 FROM contacts c WHERE lower(c.email) = lower(NEW.email)) THEN NEW.email END,
           NEW.id
    WHERE NOT EXISTS (SELECT 1 FROM contacts c WHERE c.user_id = NEW.id);
END;

CREATE TABLE api_tokens (
    id           INTEGER PRIMARY KEY,
    -- Who the token acts as: its maker (personal) or a service account.
    user_id      INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    -- SHA-256 of the token; the token itself is shown once and never kept.
    token_hash   TEXT NOT NULL UNIQUE,
    -- The token's first characters, to recognise it in lists.
    prefix       TEXT NOT NULL,
    created_by   INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    expires_at   TEXT NOT NULL,
    last_used_at TEXT,
    revoked_at   TEXT,
    revoked_by   INTEGER REFERENCES users(id) ON DELETE SET NULL
);
CREATE INDEX api_tokens_user ON api_tokens (user_id);
