-- Health checks. Each row is a URL OneTicket requests on a schedule. After
-- `failure_threshold` failed checks in a row the monitor is down and a ticket
-- is opened; the first good check after that resolves the ticket again.
CREATE TABLE monitors (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    name                 TEXT    NOT NULL,
    url                  TEXT    NOT NULL,
    enabled              INTEGER NOT NULL DEFAULT 1,
    interval_secs        INTEGER NOT NULL DEFAULT 60,
    timeout_secs         INTEGER NOT NULL DEFAULT 10,
    -- The HTTP status that counts as up. NULL means any 2xx.
    expected_status      INTEGER,
    failure_threshold    INTEGER NOT NULL DEFAULT 3,
    -- Who added it. Tickets the monitor opens are opened in their name.
    created_by           INTEGER REFERENCES users(id) ON DELETE SET NULL,

    -- What the checker last saw. 'pending' until the first good check or the
    -- monitor goes down, so a new monitor doesn't show as up before it is.
    state                TEXT    NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'up', 'down')),
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    last_checked_at      TEXT,
    last_status_code     INTEGER,
    last_response_ms     INTEGER,
    last_error           TEXT,                -- why the last check failed; NULL if it passed
    state_changed_at     TEXT,
    -- The ticket opened for the current outage. At most one per monitor.
    ticket_id            INTEGER REFERENCES tickets(id) ON DELETE SET NULL,

    created_at           TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at           TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

-- Notes written by OneTicket itself (such as "back up again" from a health
-- check) have no author account; this names who wrote them instead.
ALTER TABLE ticket_notes ADD COLUMN author_label TEXT;
