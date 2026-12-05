-- Priority (P1 highest to P4 lowest) from two fields on every ticket: how
-- many users are affected, and how badly. A matrix in Settings maps each
-- pair to a priority; priority_mode says whether the priority always follows
-- it ('automatic') or whoever works the ticket can change it ('suggested').
--
-- impact:      one (one person), team (a team), site (a site or
--              department), everyone
-- degradation: minor (minor inconvenience), degraded (degraded or slow),
--              partial (partly unusable), down (completely down)
CREATE TABLE priority_matrix (
    impact      TEXT    NOT NULL CHECK (impact IN ('one', 'team', 'site', 'everyone')),
    degradation TEXT    NOT NULL CHECK (degradation IN ('minor', 'degraded', 'partial', 'down')),
    priority    INTEGER NOT NULL CHECK (priority BETWEEN 1 AND 4),
    PRIMARY KEY (impact, degradation)
);
INSERT INTO priority_matrix (impact, degradation, priority) VALUES
    ('one',      'minor', 4), ('one',      'degraded', 4), ('one',      'partial', 3), ('one',      'down', 3),
    ('team',     'minor', 4), ('team',     'degraded', 3), ('team',     'partial', 3), ('team',     'down', 2),
    ('site',     'minor', 3), ('site',     'degraded', 3), ('site',     'partial', 2), ('site',     'down', 1),
    ('everyone', 'minor', 3), ('everyone', 'degraded', 2), ('everyone', 'partial', 1), ('everyone', 'down', 1);

ALTER TABLE ticket_settings ADD COLUMN priority_mode TEXT NOT NULL DEFAULT 'suggested'
    CHECK (priority_mode IN ('automatic', 'suggested'));

-- Existing tickets: one person, minor inconvenience, so P4.
ALTER TABLE tickets ADD COLUMN impact TEXT NOT NULL DEFAULT 'one'
    CHECK (impact IN ('one', 'team', 'site', 'everyone'));
ALTER TABLE tickets ADD COLUMN degradation TEXT NOT NULL DEFAULT 'minor'
    CHECK (degradation IN ('minor', 'degraded', 'partial', 'down'));
ALTER TABLE tickets ADD COLUMN priority INTEGER NOT NULL DEFAULT 4 CHECK (priority BETWEEN 1 AND 4);
CREATE INDEX tickets_priority ON tickets (priority);

-- History (see 0028).
CREATE TRIGGER ticket_events_impact AFTER UPDATE OF impact ON tickets
WHEN OLD.impact IS NOT NEW.impact
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'impact', OLD.impact, NEW.impact);
END;
CREATE TRIGGER ticket_events_degradation AFTER UPDATE OF degradation ON tickets
WHEN OLD.degradation IS NOT NEW.degradation
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'degradation', OLD.degradation, NEW.degradation);
END;
CREATE TRIGGER ticket_events_priority AFTER UPDATE OF priority ON tickets
WHEN OLD.priority IS NOT NEW.priority
BEGIN
    INSERT INTO ticket_events (ticket_id, actor_id, actor_label, field, old_value, new_value) VALUES (NEW.id, (SELECT actor_id FROM audit_context WHERE id = 1), (SELECT label FROM audit_context WHERE id = 1), 'priority', 'P' || OLD.priority, 'P' || NEW.priority);
END;
