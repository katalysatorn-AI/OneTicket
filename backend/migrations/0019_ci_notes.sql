-- A log of notes on each CI. Notes are internal: they never email anyone.
-- OneTicket adds a note itself when a CI's status changes (is_system = 1).
CREATE TABLE ci_notes (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    ci_id       INTEGER NOT NULL REFERENCES cis(id) ON DELETE CASCADE,
    author_id   INTEGER REFERENCES users(id) ON DELETE SET NULL,
    body        TEXT    NOT NULL,
    is_system   INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX idx_ci_notes_ci ON ci_notes(ci_id);
