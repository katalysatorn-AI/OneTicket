-- Canned responses (canned.rs): saved note texts with placeholders
-- ({contact}, {ticket}, ...) that resolvers insert into notes. Personal ones
-- belong to their maker; shared ones (owner_id NULL) are for everyone and
-- only admins change them.
CREATE TABLE canned_responses (
    id         INTEGER PRIMARY KEY,
    owner_id   INTEGER REFERENCES users(id) ON DELETE CASCADE,
    name       TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 100),
    body       TEXT NOT NULL CHECK (length(body) BETWEEN 1 AND 20000),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX canned_responses_owner ON canned_responses (owner_id);
