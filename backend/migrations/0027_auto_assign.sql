-- Auto-assign within assignment groups: a ticket given the group and no
-- assignee is assigned to one of the group's active members.
--   off          nobody (the default)
--   round_robin  members take turns, in user order
--   least_busy   whoever has the fewest open tickets (taking turns on ties)
-- last_auto_assignee_id remembers whose turn it was.
ALTER TABLE groups ADD COLUMN auto_assign TEXT NOT NULL DEFAULT 'off'
    CHECK (auto_assign IN ('off', 'round_robin', 'least_busy'));
ALTER TABLE groups ADD COLUMN last_auto_assignee_id INTEGER REFERENCES users(id) ON DELETE SET NULL;
