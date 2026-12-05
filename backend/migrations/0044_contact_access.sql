-- Contact access (contact_access.rs): contacts, who never sign in, can see
-- their ticket's public notes and reply through a single-use emailed link.
-- Links and sessions keep only a SHA-256 of their token.
CREATE TABLE contact_links (
    id          INTEGER PRIMARY KEY,
    token_hash  TEXT NOT NULL UNIQUE,
    ticket_id   INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    contact_id  INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    created_by  INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    expires_at  TEXT NOT NULL,
    used_at     TEXT
);
CREATE TABLE contact_sessions (
    token_hash  TEXT PRIMARY KEY,
    ticket_id   INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    contact_id  INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    expires_at  TEXT NOT NULL
);

-- A reply a contact wrote through their link.
ALTER TABLE ticket_notes ADD COLUMN contact_id INTEGER REFERENCES contacts(id) ON DELETE SET NULL;

-- A contact's reply isn't the team responding (SLA, see 0037 and 0038).
DROP TRIGGER tickets_sla_responded_note;
CREATE TRIGGER tickets_sla_responded_note AFTER INSERT ON ticket_notes
WHEN NEW.contact_id IS NULL
BEGIN
    UPDATE tickets SET responded_at = NEW.created_at
    WHERE id = NEW.ticket_id AND responded_at IS NULL
      AND NOT (from_portal AND created_by IS NEW.author_id);
END;
