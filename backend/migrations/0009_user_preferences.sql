-- Per-user preferences (theme, ticket list filters, ...). A generic
-- key/value store: each value is a JSON document, so new preferences need no
-- schema change. Deleting a user deletes their preferences.
CREATE TABLE user_preferences (
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    key         TEXT    NOT NULL,
    value       TEXT    NOT NULL,   -- JSON
    updated_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    PRIMARY KEY (user_id, key)
);
