-- File attachments (attachments.rs): any file on a ticket, or on one of its
-- notes, up to the size limit in ticket_settings. Stored in the database,
-- so they are encrypted and backed up with it.
CREATE TABLE ticket_attachments (
    id           INTEGER PRIMARY KEY,
    ticket_id    INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    -- The note it belongs to; NULL for the ticket itself.
    note_id      INTEGER REFERENCES ticket_notes(id) ON DELETE CASCADE,
    filename     TEXT NOT NULL,
    -- What the uploader's browser said; only for showing. Files are always
    -- served as downloads.
    content_type TEXT NOT NULL DEFAULT 'application/octet-stream',
    size         INTEGER NOT NULL,
    data         BLOB NOT NULL,
    uploaded_by  INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX ticket_attachments_ticket ON ticket_attachments (ticket_id);

-- The largest file, in MB (1 to 100).
ALTER TABLE ticket_settings ADD COLUMN attachment_max_mb INTEGER NOT NULL DEFAULT 25
    CHECK (attachment_max_mb BETWEEN 1 AND 100);

-- History (see 0028): files added and removed.
CREATE TRIGGER ticket_events_attachment_added AFTER INSERT ON ticket_attachments
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value)
    VALUES (NEW.ticket_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1),
            'attachment', NULL, NEW.filename);
END;
CREATE TRIGGER ticket_events_attachment_removed AFTER DELETE ON ticket_attachments
WHEN EXISTS (SELECT 1 FROM tickets WHERE id = OLD.ticket_id)
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value)
    VALUES (OLD.ticket_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1),
            'attachment', OLD.filename, NULL);
END;
