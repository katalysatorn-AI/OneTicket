-- 1. Admin rights come from group membership instead of a per-user flag.
--    Any group with grants_admin = 1 makes its members admins. The seeded
--    "Administrators" group is a system group and cannot be deleted.
ALTER TABLE groups ADD COLUMN grants_admin INTEGER NOT NULL DEFAULT 0;
ALTER TABLE groups ADD COLUMN is_system    INTEGER NOT NULL DEFAULT 0;

-- How a membership was created: 'manual' or 'oidc:<provider id>'. OIDC sync
-- only ever removes memberships it created itself.
ALTER TABLE group_members ADD COLUMN source TEXT NOT NULL DEFAULT 'manual';

INSERT INTO groups (name, description, grants_admin, is_system)
VALUES ('Administrators', 'Members have full admin rights', 1, 1)
ON CONFLICT(name) DO UPDATE SET grants_admin = 1, is_system = 1;

INSERT OR IGNORE INTO group_members (group_id, user_id)
SELECT (SELECT id FROM groups WHERE name = 'Administrators'), id FROM users WHERE is_admin = 1;

ALTER TABLE users DROP COLUMN is_admin;

-- 2. Users can be deleted, so tickets must not hard-reference them.
--    Rebuild tickets with ON DELETE SET NULL on created_by / assignee_id.
CREATE TABLE tickets_new (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_id    INTEGER REFERENCES tickets_new(id) ON DELETE SET NULL,
    title        TEXT    NOT NULL,
    description  TEXT    NOT NULL DEFAULT '',
    status       TEXT    NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'in_progress', 'blocked', 'resolved', 'closed')),
    created_by   INTEGER REFERENCES users(id) ON DELETE SET NULL,
    assignee_id  INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO tickets_new SELECT id, parent_id, title, description, status, created_by, assignee_id, created_at, updated_at FROM tickets;
DROP TABLE tickets;
ALTER TABLE tickets_new RENAME TO tickets;
CREATE INDEX idx_tickets_parent ON tickets(parent_id);
CREATE INDEX idx_tickets_status ON tickets(status);

-- 3. OIDC.
CREATE TABLE oidc_providers (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    slug                 TEXT    NOT NULL UNIQUE,          -- used in login/callback URLs
    name                 TEXT    NOT NULL,                 -- shown on the login button
    issuer_url           TEXT    NOT NULL,                 -- discovery: <issuer>/.well-known/openid-configuration
    client_id            TEXT    NOT NULL,
    client_secret        TEXT,                             -- NULL for public clients (PKCE only)
    scopes               TEXT    NOT NULL DEFAULT 'openid email profile groups',
    groups_claim         TEXT    NOT NULL DEFAULT 'groups', -- dot path, e.g. realm_access.roles
    allow_email_adoption INTEGER NOT NULL DEFAULT 1,
    auto_create_users    INTEGER NOT NULL DEFAULT 1,
    enabled              INTEGER NOT NULL DEFAULT 1,
    created_at           TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

-- A user can have a local password and any number of linked OIDC identities.
CREATE TABLE user_identities (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider_id INTEGER NOT NULL REFERENCES oidc_providers(id) ON DELETE CASCADE,
    subject     TEXT    NOT NULL,                          -- the provider's `sub`
    linked_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    last_login  TEXT,
    UNIQUE (provider_id, subject)
);
CREATE INDEX idx_identities_user ON user_identities(user_id);

-- In-flight logins (state -> nonce + PKCE verifier). Single use, 10 minute life.
CREATE TABLE oidc_logins (
    state         TEXT    PRIMARY KEY,
    provider_id   INTEGER NOT NULL REFERENCES oidc_providers(id) ON DELETE CASCADE,
    nonce         TEXT    NOT NULL,
    pkce_verifier TEXT    NOT NULL,
    next_path     TEXT    NOT NULL DEFAULT '/',
    created_at    TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

-- OIDC group/role -> OneTicket group.
CREATE TABLE group_oidc_mappings (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    group_id    INTEGER NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    provider_id INTEGER NOT NULL REFERENCES oidc_providers(id) ON DELETE CASCADE,
    oidc_group  TEXT    NOT NULL,
    UNIQUE (group_id, provider_id, oidc_group)
);
