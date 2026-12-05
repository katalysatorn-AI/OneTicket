-- SLAs: response and resolution targets per priority, and a due date on
-- every ticket (sla.rs).
--
-- Times are calendar time from when the ticket was opened. A target left
-- NULL means none for that priority.
CREATE TABLE sla_targets (
    priority         INTEGER PRIMARY KEY CHECK (priority BETWEEN 1 AND 4),
    response_minutes INTEGER CHECK (response_minutes > 0),
    resolve_minutes  INTEGER CHECK (resolve_minutes > 0)
);
INSERT INTO sla_targets (priority, response_minutes, resolve_minutes) VALUES
    (1, 15, 240),        -- P1: respond in 15 min, resolve in 4 h
    (2, 60, 480),        -- P2: 1 h, 8 h
    (3, 240, 4320),      -- P3: 4 h, 3 days
    (4, 1440, 7200);     -- P4: 1 day, 5 days

-- Warn (in queues, the ticket list and by notification) once this share of
-- the time to the due date has passed.
ALTER TABLE ticket_settings ADD COLUMN sla_warn_percent INTEGER NOT NULL DEFAULT 80
    CHECK (sla_warn_percent BETWEEN 1 AND 99);

-- respond_by / due_at follow the priority's targets, unless due_at was set
-- by hand (due_by_hand). responded_at is the first note, or the first move
-- out of open. sla_warned_at / sla_breached_at record that the warning and
-- breach notifications went out for the current due date.
ALTER TABLE tickets ADD COLUMN respond_by TEXT;
ALTER TABLE tickets ADD COLUMN responded_at TEXT;
ALTER TABLE tickets ADD COLUMN due_at TEXT;
ALTER TABLE tickets ADD COLUMN due_by_hand INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tickets ADD COLUMN sla_warned_at TEXT;
ALTER TABLE tickets ADD COLUMN sla_breached_at TEXT;
CREATE INDEX tickets_due ON tickets (due_at) WHERE status NOT IN ('resolved', 'closed');

-- Existing tickets: targets from their priority; responded at their first
-- note, else when they were resolved. Done tickets count as warned and
-- breached already, so nothing is sent for them.
UPDATE tickets SET
    respond_by = (SELECT strftime('%Y-%m-%dT%H:%M:%SZ', tickets.created_at, '+' || s.response_minutes || ' minutes')
                  FROM sla_targets s WHERE s.priority = tickets.priority AND s.response_minutes IS NOT NULL),
    due_at = (SELECT strftime('%Y-%m-%dT%H:%M:%SZ', tickets.created_at, '+' || s.resolve_minutes || ' minutes')
              FROM sla_targets s WHERE s.priority = tickets.priority AND s.resolve_minutes IS NOT NULL),
    responded_at = COALESCE((SELECT MIN(n.created_at) FROM ticket_notes n WHERE n.ticket_id = tickets.id),
                            CASE WHEN status IN ('resolved', 'closed') THEN COALESCE(resolved_at, updated_at) END);
UPDATE tickets SET sla_warned_at = updated_at, sla_breached_at = updated_at WHERE status IN ('resolved', 'closed');

CREATE TRIGGER tickets_sla_created AFTER INSERT ON tickets
BEGIN
    UPDATE tickets SET
        respond_by = (SELECT strftime('%Y-%m-%dT%H:%M:%SZ', NEW.created_at, '+' || s.response_minutes || ' minutes')
                      FROM sla_targets s WHERE s.priority = NEW.priority AND s.response_minutes IS NOT NULL),
        due_at = CASE WHEN NEW.due_by_hand THEN NEW.due_at ELSE
                 (SELECT strftime('%Y-%m-%dT%H:%M:%SZ', NEW.created_at, '+' || s.resolve_minutes || ' minutes')
                  FROM sla_targets s WHERE s.priority = NEW.priority AND s.resolve_minutes IS NOT NULL) END
    WHERE id = NEW.id;
END;

-- A new priority brings new targets (a due date set by hand stays).
CREATE TRIGGER tickets_sla_priority AFTER UPDATE OF priority ON tickets
WHEN OLD.priority IS NOT NEW.priority
BEGIN
    UPDATE tickets SET
        respond_by = (SELECT strftime('%Y-%m-%dT%H:%M:%SZ', NEW.created_at, '+' || s.response_minutes || ' minutes')
                      FROM sla_targets s WHERE s.priority = NEW.priority AND s.response_minutes IS NOT NULL),
        due_at = CASE WHEN NEW.due_by_hand THEN NEW.due_at ELSE
                 (SELECT strftime('%Y-%m-%dT%H:%M:%SZ', NEW.created_at, '+' || s.resolve_minutes || ' minutes')
                  FROM sla_targets s WHERE s.priority = NEW.priority AND s.resolve_minutes IS NOT NULL) END
    WHERE id = NEW.id;
END;

-- A new due date (or reopening) means new warnings when it comes close.
CREATE TRIGGER tickets_sla_due_changed AFTER UPDATE OF due_at ON tickets
WHEN OLD.due_at IS NOT NEW.due_at
BEGIN
    UPDATE tickets SET sla_warned_at = NULL, sla_breached_at = NULL WHERE id = NEW.id;
END;
CREATE TRIGGER tickets_sla_reopened AFTER UPDATE OF status ON tickets
WHEN OLD.status IN ('resolved', 'closed') AND NEW.status NOT IN ('resolved', 'closed')
BEGIN
    UPDATE tickets SET sla_warned_at = NULL, sla_breached_at = NULL WHERE id = NEW.id;
END;

-- First response: the first note, or the first move out of open.
CREATE TRIGGER tickets_sla_responded_note AFTER INSERT ON ticket_notes
BEGIN
    UPDATE tickets SET responded_at = NEW.created_at WHERE id = NEW.ticket_id AND responded_at IS NULL;
END;
CREATE TRIGGER tickets_sla_responded_status AFTER UPDATE OF status ON tickets
WHEN OLD.status = 'open' AND NEW.status != 'open'
BEGIN
    UPDATE tickets SET responded_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = NEW.id AND responded_at IS NULL;
END;

-- History (see 0028): due dates set or cleared by hand. (Ones that follow
-- the priority aren't recorded: the priority change is.)
CREATE TRIGGER ticket_events_due AFTER UPDATE OF due_at ON tickets
WHEN OLD.due_at IS NOT NEW.due_at AND (NEW.due_by_hand OR OLD.due_by_hand)
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'due_at', OLD.due_at, NEW.due_at);
END;

-- Notifications: two new kinds, so the table is rebuilt for its CHECK.
CREATE TABLE notifications_new (
    id          INTEGER PRIMARY KEY,
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    ticket_id   INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('assigned', 'assigned_group', 'note', 'status', 'sla_warning', 'sla_breached')),
    actor_id    INTEGER REFERENCES users(id) ON DELETE SET NULL,
    detail      TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    read_at     TEXT
);
INSERT INTO notifications_new SELECT id, user_id, ticket_id, kind, actor_id, detail, created_at, read_at FROM notifications;
DROP TABLE notifications;
ALTER TABLE notifications_new RENAME TO notifications;
CREATE INDEX notifications_user ON notifications (user_id, id DESC);
CREATE INDEX notifications_unread ON notifications (user_id) WHERE read_at IS NULL;
