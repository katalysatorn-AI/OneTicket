-- Users. `auth_provider` + `external_subject` let OIDC (e.g. PocketID) users
-- live alongside local users later; local users have a password_hash.
CREATE TABLE users (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    username         TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    display_name     TEXT,
    email            TEXT,
    password_hash    TEXT,                      -- argon2id PHC string (includes salt); NULL for external users
    auth_provider    TEXT    NOT NULL DEFAULT 'local',
    external_subject TEXT,                      -- e.g. OIDC `sub`
    is_admin         INTEGER NOT NULL DEFAULT 0,
    created_at       TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    UNIQUE (auth_provider, external_subject)
);

CREATE TABLE sessions (
    token       TEXT    PRIMARY KEY,
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    expires_at  TEXT    NOT NULL
);
CREATE INDEX idx_sessions_user ON sessions(user_id);

-- One ticket type. Cascading is modelled by parent_id: any ticket can spawn
-- child tickets, which can spawn their own, and so on.
-- Display ID is derived: TICK + zero-padded id (TICK00001).
CREATE TABLE tickets (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_id    INTEGER REFERENCES tickets(id) ON DELETE SET NULL,
    title        TEXT    NOT NULL,
    description  TEXT    NOT NULL DEFAULT '',
    status       TEXT    NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'in_progress', 'blocked', 'resolved', 'closed')),
    created_by   INTEGER NOT NULL REFERENCES users(id),
    assignee_id  INTEGER REFERENCES users(id),
    created_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX idx_tickets_parent ON tickets(parent_id);
CREATE INDEX idx_tickets_status ON tickets(status);
