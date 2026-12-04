-- Notes on a ticket. A public note is emailed to the ticket's contact; the
-- outcome of that send is kept on the note so resolvers can see whether the
-- caller actually got it. Internal notes never leave OneTicket.
CREATE TABLE ticket_notes (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    ticket_id    INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    author_id    INTEGER REFERENCES users(id) ON DELETE SET NULL,
    body         TEXT    NOT NULL,
    is_public    INTEGER NOT NULL DEFAULT 0,
    -- NULL for internal notes. 'pending' while sending, then 'sent',
    -- 'failed' (the mail server refused or was unreachable) or 'skipped'
    -- (nothing to send to: no contact, no email address, or SMTP off).
    email_status TEXT    CHECK (email_status IN ('pending', 'sent', 'failed', 'skipped')),
    email_to     TEXT,                       -- the address it went (or would have gone) to
    email_error  TEXT,                       -- why it failed or was skipped
    created_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX idx_ticket_notes_ticket ON ticket_notes(ticket_id);

-- How public-note emails are worded. A single row (id = 1), edited by admins
-- in Settings. `{name}` in the greeting is replaced with the contact's name.
CREATE TABLE note_email_settings (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    greeting    TEXT    NOT NULL DEFAULT 'Hello {name},',
    signature   TEXT    NOT NULL DEFAULT 'Kind regards,
The support team',
    updated_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO note_email_settings (id) VALUES (1);
