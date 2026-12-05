-- Assignment groups: tickets can be assigned to a group (a team), and
-- optionally to one of its members. Any group can be an assignment group;
-- membership works as for every group (by hand or from OIDC mappings), and a
-- user can be in several.
ALTER TABLE groups ADD COLUMN is_assignment INTEGER NOT NULL DEFAULT 0;

ALTER TABLE tickets ADD COLUMN assignment_group_id INTEGER REFERENCES groups(id) ON DELETE SET NULL;
CREATE INDEX idx_tickets_assignment_group ON tickets(assignment_group_id);
