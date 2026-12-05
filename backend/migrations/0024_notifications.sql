-- In-app notifications: what happened on a ticket that concerns a user,
-- shown under the bell in the top bar. Written by OneTicket when someone
-- else assigns a ticket to the user or their group, adds a note, or changes
-- the status of a ticket the user is assigned to or opened.
CREATE TABLE notifications (
    id          INTEGER PRIMARY KEY,
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    ticket_id   INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('assigned', 'assigned_group', 'note', 'status')),
    actor_id    INTEGER REFERENCES users(id) ON DELETE SET NULL,
    -- Short text for the list, e.g. the new status or the group's name.
    detail      TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    read_at     TEXT
);
CREATE INDEX notifications_user ON notifications (user_id, id DESC);
CREATE INDEX notifications_unread ON notifications (user_id) WHERE read_at IS NULL;
