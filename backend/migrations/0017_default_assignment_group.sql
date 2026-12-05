-- Default assignment group: new tickets get it when no group is chosen
-- (set by admins in Settings > Tickets). Deleting the group clears it.
ALTER TABLE ticket_settings ADD COLUMN default_assignment_group_id INTEGER REFERENCES groups(id) ON DELETE SET NULL;
