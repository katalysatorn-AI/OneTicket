-- CI history: every change to a CI, shown with its notes in the History
-- card on the CI page. Like ticket history (0028, 0029): recorded by
-- triggers, with who did it from audit_context (see audit.rs). Values are
-- as shown at the time: names rather than ids.
CREATE TABLE ci_events (
    id           INTEGER PRIMARY KEY,
    ci_id        INTEGER NOT NULL REFERENCES cis(id) ON DELETE CASCADE,
    actor_id     INTEGER REFERENCES users(id) ON DELETE SET NULL,
    actor_label  TEXT,
    -- created, name, description, status, kind, owner_group, contact,
    -- parent, child, attribute, attribute_moved, ticket, monitor, service,
    -- note
    field        TEXT NOT NULL,
    old_value    TEXT,
    new_value    TEXT,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX ci_events_ci ON ci_events (ci_id, id);

-- The CI itself.
CREATE TRIGGER ci_events_created AFTER INSERT ON cis
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'created', NEW.name);
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, new_value)
    SELECT NEW.parent_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'child', (CASE WHEN NEW.id < 10000 THEN printf('CI%05d', NEW.id) ELSE 'CI0' || NEW.id END) || ' ' || NEW.name
    WHERE NEW.parent_id IS NOT NULL;
END;

CREATE TRIGGER ci_events_name AFTER UPDATE OF name ON cis
WHEN OLD.name IS NOT NEW.name
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'name', OLD.name, NEW.name);
END;

CREATE TRIGGER ci_events_description AFTER UPDATE OF description ON cis
WHEN OLD.description IS NOT NEW.description
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'description', OLD.description, NEW.description);
END;

CREATE TRIGGER ci_events_status AFTER UPDATE OF status ON cis
WHEN OLD.status IS NOT NEW.status
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'status', OLD.status, NEW.status);
END;

CREATE TRIGGER ci_events_kind AFTER UPDATE OF kind_id ON cis
WHEN OLD.kind_id IS NOT NEW.kind_id
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'kind', (SELECT name FROM ci_kinds WHERE id = OLD.kind_id), (SELECT name FROM ci_kinds WHERE id = NEW.kind_id));
END;

CREATE TRIGGER ci_events_owner_group AFTER UPDATE OF owner_group_id ON cis
WHEN OLD.owner_group_id IS NOT NEW.owner_group_id
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'owner_group', (SELECT name FROM groups WHERE id = OLD.owner_group_id), (SELECT name FROM groups WHERE id = NEW.owner_group_id));
END;

CREATE TRIGGER ci_events_contact AFTER UPDATE OF contact_id ON cis
WHEN OLD.contact_id IS NOT NEW.contact_id
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'contact', (SELECT name FROM contacts WHERE id = OLD.contact_id), (SELECT name FROM contacts WHERE id = NEW.contact_id));
END;

-- Parent: on the CI, and "child removed" / "child added" on the old and
-- new parent.
CREATE TRIGGER ci_events_parent AFTER UPDATE OF parent_id ON cis
WHEN OLD.parent_id IS NOT NEW.parent_id
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'parent',
        (SELECT (CASE WHEN id < 10000 THEN printf('CI%05d', id) ELSE 'CI0' || id END) || ' ' || name FROM cis WHERE id = OLD.parent_id),
        (SELECT (CASE WHEN id < 10000 THEN printf('CI%05d', id) ELSE 'CI0' || id END) || ' ' || name FROM cis WHERE id = NEW.parent_id));
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value)
    SELECT OLD.parent_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'child', (CASE WHEN NEW.id < 10000 THEN printf('CI%05d', NEW.id) ELSE 'CI0' || NEW.id END) || ' ' || NEW.name
    WHERE OLD.parent_id IS NOT NULL AND EXISTS (SELECT 1 FROM cis WHERE id = OLD.parent_id);
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, new_value)
    SELECT NEW.parent_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'child', (CASE WHEN NEW.id < 10000 THEN printf('CI%05d', NEW.id) ELSE 'CI0' || NEW.id END) || ' ' || NEW.name
    WHERE NEW.parent_id IS NOT NULL;
END;

-- A deleted CI: "child removed" on its parent (its own history goes with it).
CREATE TRIGGER ci_events_deleted AFTER DELETE ON cis
WHEN OLD.parent_id IS NOT NULL
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value)
    SELECT OLD.parent_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'child', (CASE WHEN OLD.id < 10000 THEN printf('CI%05d', OLD.id) ELSE 'CI0' || OLD.id END) || ' ' || OLD.name
    WHERE EXISTS (SELECT 1 FROM cis WHERE id = OLD.parent_id);
END;

-- Attributes: "key: value" added, removed or changed, and moved in the list
-- (old_value the key, new_value its new place, 1 = first).
CREATE TRIGGER ci_events_attribute_added AFTER INSERT ON ci_attributes
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, new_value) VALUES (NEW.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'attribute', NEW.key || ': ' || NEW.value);
END;
CREATE TRIGGER ci_events_attribute_removed AFTER DELETE ON ci_attributes
WHEN EXISTS (SELECT 1 FROM cis WHERE id = OLD.ci_id)
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value) VALUES (OLD.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'attribute', OLD.key || ': ' || OLD.value);
END;
CREATE TRIGGER ci_events_attribute_changed AFTER UPDATE OF value ON ci_attributes
WHEN OLD.value IS NOT NEW.value
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'attribute', OLD.key || ': ' || OLD.value, NEW.key || ': ' || NEW.value);
END;
CREATE TRIGGER ci_events_attribute_moved AFTER UPDATE OF position ON ci_attributes
WHEN OLD.position IS NOT NEW.position
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'attribute_moved', NEW.key, NEW.position + 1);
END;

-- Tickets about the CI: linked and unlinked.
CREATE TRIGGER ci_events_ticket_added AFTER INSERT ON ticket_cis
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, new_value)
    SELECT NEW.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'ticket', (CASE WHEN t.id < 10000 THEN printf('TICK%05d', t.id) ELSE 'TICK0' || t.id END) || ' ' || t.title
    FROM tickets t WHERE t.id = NEW.ticket_id;
END;
CREATE TRIGGER ci_events_ticket_removed AFTER DELETE ON ticket_cis
WHEN EXISTS (SELECT 1 FROM cis WHERE id = OLD.ci_id)
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value)
    SELECT OLD.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'ticket', (CASE WHEN t.id < 10000 THEN printf('TICK%05d', t.id) ELSE 'TICK0' || t.id END) || ' ' || t.title
    FROM tickets t WHERE t.id = OLD.ticket_id;
END;

-- Health checks watching the CI: URL checks and webhook services.
CREATE TRIGGER ci_events_monitor_linked AFTER UPDATE OF ci_id ON monitors
WHEN OLD.ci_id IS NOT NEW.ci_id
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value)
    SELECT OLD.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'monitor', NEW.name
    WHERE OLD.ci_id IS NOT NULL AND EXISTS (SELECT 1 FROM cis WHERE id = OLD.ci_id);
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, new_value)
    SELECT NEW.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'monitor', NEW.name
    WHERE NEW.ci_id IS NOT NULL;
END;
CREATE TRIGGER ci_events_monitor_deleted AFTER DELETE ON monitors
WHEN OLD.ci_id IS NOT NULL
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value)
    SELECT OLD.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'monitor', OLD.name
    WHERE EXISTS (SELECT 1 FROM cis WHERE id = OLD.ci_id);
END;
CREATE TRIGGER ci_events_service_added AFTER INSERT ON webhook_services
WHEN NEW.ci_id IS NOT NULL
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, new_value) VALUES (NEW.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'service', NEW.name);
END;
CREATE TRIGGER ci_events_service_linked AFTER UPDATE OF ci_id ON webhook_services
WHEN OLD.ci_id IS NOT NEW.ci_id
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value)
    SELECT OLD.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'service', NEW.name
    WHERE OLD.ci_id IS NOT NULL AND EXISTS (SELECT 1 FROM cis WHERE id = OLD.ci_id);
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, new_value)
    SELECT NEW.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'service', NEW.name
    WHERE NEW.ci_id IS NOT NULL;
END;
CREATE TRIGGER ci_events_service_deleted AFTER DELETE ON webhook_services
WHEN OLD.ci_id IS NOT NULL
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, old_value)
    SELECT OLD.ci_id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'service', OLD.name
    WHERE EXISTS (SELECT 1 FROM cis WHERE id = OLD.ci_id);
END;

-- Notes (not the old "Status changed" log lines: status is a change now).
CREATE TRIGGER ci_events_note AFTER INSERT ON ci_notes
WHEN NEW.is_system = 0
BEGIN
    INSERT INTO ci_events (ci_id, actor_id, actor_label, field, new_value) VALUES (NEW.ci_id, NEW.author_id, (SELECT label FROM audit_context WHERE id = 1), 'note', 'internal');
END;

-- History so far: when each CI was created, its notes, its children (as of
-- when the child was created, or the parent if later), and its status
-- changes, from the "Status changed from X to Y." log lines.
INSERT INTO ci_events (ci_id, field, new_value, created_at)
SELECT id, 'created', name, created_at FROM cis;
INSERT INTO ci_events (ci_id, actor_id, field, new_value, created_at)
SELECT ci_id, author_id, 'note', 'internal', created_at FROM ci_notes WHERE is_system = 0;
INSERT INTO ci_events (ci_id, field, new_value, created_at)
SELECT c.parent_id, 'child', (CASE WHEN c.id < 10000 THEN printf('CI%05d', c.id) ELSE 'CI0' || c.id END) || ' ' || c.name, MAX(c.created_at, p.created_at)
FROM cis c JOIN cis p ON p.id = c.parent_id;
INSERT INTO ci_events (ci_id, actor_id, field, old_value, new_value, created_at)
SELECT ci_id, author_id, 'status',
       substr(body, 21, instr(body, ' to ') - 21),
       rtrim(substr(body, instr(body, ' to ') + 4), '.'),
       created_at
FROM ci_notes
WHERE is_system = 1 AND body LIKE 'Status changed from % to %.';
