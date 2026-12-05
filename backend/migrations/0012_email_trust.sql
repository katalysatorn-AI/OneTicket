-- Make the email that OIDC adoption matches on trustworthy.
--
-- Adoption links a first SSO sign-in to the existing user with the same
-- email. That is only safe if that email was set by an administrator or by
-- the identity provider, never chosen freely by the user.

-- Instance-wide account settings. A single row (id = 1), edited by admins.
-- users_can_change_email: let users change their own email. Off by default.
-- Emails users set themselves are never used for adoption.
CREATE TABLE account_settings (
    id                     INTEGER PRIMARY KEY CHECK (id = 1),
    users_can_change_email INTEGER NOT NULL DEFAULT 0,
    updated_at             TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO account_settings (id) VALUES (1);

-- 1 when the user set their current email themselves. Adoption skips such
-- users. Cleared when an admin or the identity provider sets the email.
ALTER TABLE users ADD COLUMN email_self_set INTEGER NOT NULL DEFAULT 0;

-- The identity provider that manages this user's profile, and which fields it
-- manages. Managed fields are synced on every SSO sign-in and can't be edited
-- in OneTicket, not even by admins. Set on SSO sign-in, cleared on unlink.
ALTER TABLE users ADD COLUMN managed_by    INTEGER REFERENCES oidc_providers(id) ON DELETE SET NULL;
ALTER TABLE users ADD COLUMN managed_name  INTEGER NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN managed_email INTEGER NOT NULL DEFAULT 0;

-- Users already linked to a provider become managed by the provider they
-- signed in with most recently. Their next SSO sign-in refreshes the fields.
UPDATE users SET
    managed_by = (SELECT i.provider_id FROM user_identities i WHERE i.user_id = users.id
                  ORDER BY i.last_login IS NULL, i.last_login DESC, i.id DESC LIMIT 1),
    managed_name = (display_name IS NOT NULL),
    managed_email = (email IS NOT NULL)
WHERE EXISTS (SELECT 1 FROM user_identities i WHERE i.user_id = users.id);

-- Emails are unique per user (case-insensitive), so adoption can never be
-- ambiguous. Existing duplicates keep the email on one user (the one with a
-- linked identity, else the oldest) and clear it on the others.
UPDATE users SET email = NULL
WHERE email IS NOT NULL
  AND id <> (SELECT u2.id FROM users u2 WHERE u2.email = users.email COLLATE NOCASE
             ORDER BY EXISTS (SELECT 1 FROM user_identities i WHERE i.user_id = u2.id) DESC, u2.id
             LIMIT 1);
CREATE UNIQUE INDEX idx_users_email ON users(email COLLATE NOCASE) WHERE email IS NOT NULL;
