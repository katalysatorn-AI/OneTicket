-- Ticket history (audit log): every change to a ticket, shown on its
-- History tab. Recorded by triggers, so no code path can forget it: user
-- edits, resolve rules, health checks and webhooks, auto-close, and side
-- effects such as a deleted user or group being taken off tickets.
--
-- Who did it comes from audit_context, a single row that each write
-- transaction sets first (see audit.rs) and clears before committing.
-- SQLite allows one write transaction at a time, so a transaction only
-- ever sees its own context. Changes made without one are recorded with
-- no actor (shown as OneTicket).
CREATE TABLE audit_context (
    id        INTEGER PRIMARY KEY CHECK (id = 1),
    actor_id  INTEGER,
    -- e.g. 'Webhook "Pangolin"', 'URL check "Plex"', 'Auto-close',
    -- 'Resolve rules' (on top of the user whose change set them off).
    label     TEXT
);
INSERT INTO audit_context (id) VALUES (1);

CREATE TABLE ticket_events (
    id           INTEGER PRIMARY KEY,
    ticket_id    INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    actor_id     INTEGER REFERENCES users(id) ON DELETE SET NULL,
    actor_label  TEXT,
    -- created, title, description, status, group, assignee, parent,
    -- resolve_children, resolve_when_children_done, contact, ci, note
    field        TEXT NOT NULL,
    -- As shown at the time: names rather than ids. NULL: none (e.g. a
    -- contact added has only new_value).
    old_value    TEXT,
    new_value    TEXT,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX ticket_events_ticket ON ticket_events (ticket_id, id);

CREATE TRIGGER ticket_events_created AFTER INSERT ON tickets
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, COALESCE((SELECT actor_id FROM audit_context WHERE id = 1), NEW.created_by), (SELECT label FROM audit_context WHERE id = 1), 'created', NULL, NEW.title);
END;

CREATE TRIGGER ticket_events_title AFTER UPDATE OF title ON tickets
WHEN OLD.title IS NOT NEW.title
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'title', OLD.title, NEW.title);
END;

CREATE TRIGGER ticket_events_description AFTER UPDATE OF description ON tickets
WHEN OLD.description IS NOT NEW.description
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'description', OLD.description, NEW.description);
END;

CREATE TRIGGER ticket_events_status AFTER UPDATE OF status ON tickets
WHEN OLD.status IS NOT NEW.status
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'status', OLD.status, NEW.status);
END;

CREATE TRIGGER ticket_events_group AFTER UPDATE OF assignment_group_id ON tickets
WHEN OLD.assignment_group_id IS NOT NEW.assignment_group_id
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'group', (SELECT name FROM groups WHERE id = OLD.assignment_group_id), (SELECT name FROM groups WHERE id = NEW.assignment_group_id));
END;

CREATE TRIGGER ticket_events_assignee AFTER UPDATE OF assignee_id ON tickets
WHEN OLD.assignee_id IS NOT NEW.assignee_id
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'assignee', (SELECT COALESCE(NULLIF(display_name, ''), username) FROM users WHERE id = OLD.assignee_id), (SELECT COALESCE(NULLIF(display_name, ''), username) FROM users WHERE id = NEW.assignee_id));
END;

CREATE TRIGGER ticket_events_parent AFTER UPDATE OF parent_id ON tickets
WHEN OLD.parent_id IS NOT NEW.parent_id
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'parent', (CASE WHEN OLD.parent_id IS NULL THEN NULL WHEN OLD.parent_id < 10000 THEN printf('TICK%05d', OLD.parent_id) ELSE 'TICK0' || OLD.parent_id END), (CASE WHEN NEW.parent_id IS NULL THEN NULL WHEN NEW.parent_id < 10000 THEN printf('TICK%05d', NEW.parent_id) ELSE 'TICK0' || NEW.parent_id END));
END;

CREATE TRIGGER ticket_events_resolve_children AFTER UPDATE OF resolve_children ON tickets
WHEN OLD.resolve_children IS NOT NEW.resolve_children
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'resolve_children', CASE OLD.resolve_children WHEN 1 THEN 'on' ELSE 'off' END, CASE NEW.resolve_children WHEN 1 THEN 'on' ELSE 'off' END);
END;

CREATE TRIGGER ticket_events_resolve_when_children_done AFTER UPDATE OF resolve_when_children_done ON tickets
WHEN OLD.resolve_when_children_done IS NOT NEW.resolve_when_children_done
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'resolve_when_children_done', CASE OLD.resolve_when_children_done WHEN 1 THEN 'on' ELSE 'off' END, CASE NEW.resolve_when_children_done WHEN 1 THEN 'on' ELSE 'off' END);
END;

CREATE TRIGGER ticket_events_contact_added AFTER INSERT ON ticket_contacts
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.ticket_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'contact', NULL, COALESCE((SELECT name FROM contacts WHERE id = NEW.contact_id), 'a deleted contact'));
END;
CREATE TRIGGER ticket_events_contact_removed AFTER DELETE ON ticket_contacts
WHEN EXISTS (SELECT 1 FROM tickets WHERE id = OLD.ticket_id)
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (OLD.ticket_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'contact', COALESCE((SELECT name FROM contacts WHERE id = OLD.contact_id), 'a deleted contact'), NULL);
END;

CREATE TRIGGER ticket_events_ci_added AFTER INSERT ON ticket_cis
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.ticket_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'ci', NULL, (CASE WHEN NEW.ci_id IS NULL THEN NULL WHEN NEW.ci_id < 10000 THEN printf('CI%05d', NEW.ci_id) ELSE 'CI0' || NEW.ci_id END) || COALESCE(' ' || (SELECT name FROM cis WHERE id = NEW.ci_id), ''));
END;
CREATE TRIGGER ticket_events_ci_removed AFTER DELETE ON ticket_cis
WHEN EXISTS (SELECT 1 FROM tickets WHERE id = OLD.ticket_id)
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (OLD.ticket_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'ci', (CASE WHEN OLD.ci_id IS NULL THEN NULL WHEN OLD.ci_id < 10000 THEN printf('CI%05d', OLD.ci_id) ELSE 'CI0' || OLD.ci_id END) || COALESCE(' ' || (SELECT name FROM cis WHERE id = OLD.ci_id), ''), NULL);
END;

CREATE TRIGGER ticket_events_note AFTER INSERT ON ticket_notes
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.ticket_id, NEW.author_id, COALESCE(NEW.author_label, (SELECT label FROM audit_context WHERE id = 1)), 'note', NULL, CASE NEW.is_public WHEN 1 THEN 'public' ELSE 'internal' END);
END;

-- History so far: when each ticket was opened, and its notes.
INSERT INTO ticket_events (ticket_id, actor_id, field, new_value, created_at)
SELECT id, created_by, 'created', title, created_at FROM tickets;
INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, new_value, created_at)
SELECT ticket_id, author_id, author_label, 'note', CASE is_public WHEN 1 THEN 'public' ELSE 'internal' END, created_at
FROM ticket_notes;
