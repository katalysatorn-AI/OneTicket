-- Who last changed each ticket, for ticket lists: a user (updated_by_id),
-- or something acting on its own (updated_by_label, e.g. a health check or
-- a webhook), as in History (see 0028).
--
-- Kept up to date by triggers: every History entry (ticket_events, written
-- by the triggers in 0028 and later with the audit context's actor) and
-- every note. A new ticket starts with its creator.
ALTER TABLE tickets ADD COLUMN updated_by_id INTEGER REFERENCES users(id) ON DELETE SET NULL;
ALTER TABLE tickets ADD COLUMN updated_by_label TEXT;

-- Existing tickets: the latest History entry or note, else the creator.
UPDATE tickets SET updated_by_id = created_by;
UPDATE tickets SET (updated_by_id, updated_by_label) = (
    SELECT actor, label FROM (
        SELECT actor_id AS actor, actor_label AS label, created_at, 1 AS k, id
        FROM ticket_events WHERE ticket_id = tickets.id
        UNION ALL
        SELECT author_id, NULL, created_at, 0, id FROM ticket_notes WHERE ticket_id = tickets.id
    ) ORDER BY created_at DESC, k DESC, id DESC LIMIT 1
)
WHERE EXISTS (SELECT 1 FROM ticket_events e WHERE e.ticket_id = tickets.id)
   OR EXISTS (SELECT 1 FROM ticket_notes n WHERE n.ticket_id = tickets.id);

CREATE TRIGGER tickets_updated_by_created AFTER INSERT ON tickets
WHEN NEW.updated_by_id IS NULL AND NEW.updated_by_label IS NULL
BEGIN
    UPDATE tickets SET updated_by_id = NEW.created_by WHERE id = NEW.id;
END;

CREATE TRIGGER ticket_events_updated_by AFTER INSERT ON ticket_events
BEGIN
    UPDATE tickets SET updated_by_id = NEW.actor_id, updated_by_label = NEW.actor_label WHERE id = NEW.ticket_id;
END;

CREATE TRIGGER ticket_notes_updated_by AFTER INSERT ON ticket_notes
BEGIN
    UPDATE tickets SET updated_by_id = NEW.author_id, updated_by_label = NULL WHERE id = NEW.ticket_id;
END;
