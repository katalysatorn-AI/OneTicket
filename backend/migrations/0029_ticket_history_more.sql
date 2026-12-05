-- More of a ticket's history (see 0028): children added and removed (shown
-- on the parent), contacts and CIs moved in the list, and whether a public
-- note's email was sent or failed. Values are as shown at the time.

-- A new ticket created under a parent: "child added" on the parent.
CREATE TRIGGER ticket_events_child_created AFTER INSERT ON tickets
WHEN NEW.parent_id IS NOT NULL
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.parent_id, COALESCE((SELECT actor_id FROM audit_context WHERE id = 1), NEW.created_by), (SELECT label FROM audit_context WHERE id = 1), 'child', NULL, (CASE WHEN NEW.id < 10000 THEN printf('TICK%05d', NEW.id) ELSE 'TICK0' || NEW.id END) || ' ' || NEW.title);
END;

-- A ticket moved to another parent (or a parent inserted above it):
-- "child removed" on the old parent and "child added" on the new one.
CREATE TRIGGER ticket_events_child_moved AFTER UPDATE OF parent_id ON tickets
WHEN OLD.parent_id IS NOT NEW.parent_id
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value)
    SELECT OLD.parent_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'child', (CASE WHEN NEW.id < 10000 THEN printf('TICK%05d', NEW.id) ELSE 'TICK0' || NEW.id END) || ' ' || NEW.title, NULL
    WHERE OLD.parent_id IS NOT NULL;
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value)
    SELECT NEW.parent_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'child', NULL, (CASE WHEN NEW.id < 10000 THEN printf('TICK%05d', NEW.id) ELSE 'TICK0' || NEW.id END) || ' ' || NEW.title
    WHERE NEW.parent_id IS NOT NULL;
END;

-- A contact or CI moved in the ticket's list: old_value is its name,
-- new_value its new place (1 = first).
CREATE TRIGGER ticket_events_contact_moved AFTER UPDATE OF position ON ticket_contacts
WHEN OLD.position IS NOT NEW.position
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.ticket_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'contact_moved', COALESCE((SELECT name FROM contacts WHERE id = NEW.contact_id), 'a deleted contact'), NEW.position + 1);
END;
CREATE TRIGGER ticket_events_ci_moved AFTER UPDATE OF position ON ticket_cis
WHEN OLD.position IS NOT NEW.position
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.ticket_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'ci_moved', (CASE WHEN NEW.ci_id < 10000 THEN printf('CI%05d', NEW.ci_id) ELSE 'CI0' || NEW.ci_id END) || COALESCE(' ' || (SELECT name FROM cis WHERE id = NEW.ci_id), ''), NEW.position + 1);
END;

-- A public note's email: sent (new_value: to whom) or failed (new_value:
-- to whom and why). Sent by OneTicket in the background, so no actor.
CREATE TRIGGER ticket_events_email AFTER UPDATE OF email_status ON ticket_notes
WHEN OLD.email_status IS NOT NEW.email_status AND NEW.email_status IN ('sent', 'failed')
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.ticket_id, NULL, NULL, 'email_' || NEW.email_status, NULL, COALESCE(NEW.email_to, '') || CASE WHEN NEW.email_status = 'failed' THEN COALESCE(': ' || NEW.email_error, '') ELSE '' END);
END;

-- Children so far, on their parents: as of when the child was created, or
-- the parent if that is later (a parent inserted above an older ticket);
-- who did it is known only in the first case.
INSERT INTO ticket_events (ticket_id, actor_id, field, new_value, created_at)
SELECT c.parent_id, CASE WHEN c.created_at >= p.created_at THEN c.created_by END, 'child',
       (CASE WHEN c.id < 10000 THEN printf('TICK%05d', c.id) ELSE 'TICK0' || c.id END) || ' ' || c.title,
       MAX(c.created_at, p.created_at)
FROM tickets c JOIN tickets p ON p.id = c.parent_id;

-- Public notes' emails so far, as of when each note was added.
INSERT INTO ticket_events (ticket_id, field, new_value, created_at)
SELECT ticket_id, 'email_' || email_status, COALESCE(email_to, '') || CASE WHEN email_status = 'failed' THEN COALESCE(': ' || email_error, '') ELSE '' END, created_at
FROM ticket_notes WHERE email_status IN ('sent', 'failed');
