-- Contacts are people a ticket is about (the affected user / caller). They
-- are not users: they cannot sign in and have no groups. For now they only
-- carry a name and an optional email address.
CREATE TABLE contacts (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT    NOT NULL,
    email       TEXT    UNIQUE COLLATE NOCASE,   -- NULL allowed (e.g. phone-only callers); unique when set
    created_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX idx_contacts_name ON contacts(name COLLATE NOCASE);

-- The affected user / caller on a ticket. Deleting a contact clears it.
ALTER TABLE tickets ADD COLUMN contact_id INTEGER REFERENCES contacts(id) ON DELETE SET NULL;
CREATE INDEX idx_tickets_contact ON tickets(contact_id);
