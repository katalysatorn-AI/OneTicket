-- Resolvers can't close tickets: a resolved ticket closes by itself after
-- `close_after_days`, and a closed ticket is read-only.
CREATE TABLE ticket_settings (
    id                INTEGER PRIMARY KEY CHECK (id = 1),
    close_after_days  INTEGER NOT NULL DEFAULT 7
);
INSERT INTO ticket_settings (id) VALUES (1);

-- When the ticket was last resolved / closed. Kept by the triggers below, so
-- every way of changing a status (users, resolve rules, health checks, the
-- auto-close job) sets them.
ALTER TABLE tickets ADD COLUMN resolved_at TEXT;
ALTER TABLE tickets ADD COLUMN closed_at TEXT;
-- Best guess for tickets already resolved or closed.
UPDATE tickets SET resolved_at = updated_at WHERE status IN ('resolved', 'closed');
UPDATE tickets SET closed_at = updated_at WHERE status = 'closed';
CREATE INDEX idx_tickets_resolved ON tickets(status, resolved_at);

CREATE TRIGGER tickets_status_times AFTER UPDATE OF status ON tickets
WHEN NEW.status IS NOT OLD.status
BEGIN
    UPDATE tickets SET
        resolved_at = CASE
            WHEN NEW.status = 'resolved' THEN strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
            WHEN NEW.status = 'closed' THEN COALESCE(OLD.resolved_at, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
            ELSE NULL END,
        closed_at = CASE WHEN NEW.status = 'closed' THEN strftime('%Y-%m-%dT%H:%M:%SZ', 'now') ELSE NULL END
    WHERE id = NEW.id;
END;

CREATE TRIGGER tickets_status_times_insert AFTER INSERT ON tickets
WHEN NEW.status IN ('resolved', 'closed')
BEGIN
    UPDATE tickets SET
        resolved_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
        closed_at = CASE WHEN NEW.status = 'closed' THEN strftime('%Y-%m-%dT%H:%M:%SZ', 'now') END
    WHERE id = NEW.id;
END;
