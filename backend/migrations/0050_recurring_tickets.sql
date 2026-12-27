-- Recurring tickets (recurring.rs): a template that opens a ticket on a
-- schedule, e.g. monthly patching. Times are kept as a local time and a time
-- zone, so 09:00 stays 09:00 when the clocks change.
CREATE TABLE recurring_tickets (
    id                  INTEGER PRIMARY KEY,
    -- The ticket. title and description can hold {{date}}, {{month}}, ...
    title               TEXT    NOT NULL,
    description         TEXT    NOT NULL DEFAULT '',
    impact              TEXT    NOT NULL DEFAULT 'one',
    degradation         TEXT    NOT NULL DEFAULT 'minor',
    -- NULL (or a group that no longer takes tickets): the default group.
    assignment_group_id INTEGER REFERENCES groups(id) ON DELETE SET NULL,
    -- The schedule: every `every` units, counted from start_on.
    unit                TEXT    NOT NULL CHECK (unit IN ('day', 'week', 'month')),
    every               INTEGER NOT NULL DEFAULT 1 CHECK (every >= 1),
    -- Weekly: ISO weekdays as a JSON array, 1 (Monday) to 7 (Sunday).
    weekdays            TEXT    NOT NULL DEFAULT '[]',
    -- Monthly: the day; in a shorter month, its last day.
    month_day           INTEGER CHECK (month_day BETWEEN 1 AND 31),
    start_on            TEXT    NOT NULL,
    at_time             TEXT    NOT NULL,
    timezone            TEXT    NOT NULL,
    enabled             INTEGER NOT NULL DEFAULT 1,
    -- When the next ticket is due (UTC); NULL while off.
    next_at             TEXT,
    last_at             TEXT,
    last_ticket_id      INTEGER REFERENCES tickets(id) ON DELETE SET NULL,
    -- Why the last attempt failed; it is tried again until it works.
    last_error          TEXT,
    created_at          TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at          TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX idx_recurring_tickets_next ON recurring_tickets(next_at) WHERE next_at IS NOT NULL;

CREATE TABLE recurring_ticket_contacts (
    recurring_id INTEGER NOT NULL REFERENCES recurring_tickets(id) ON DELETE CASCADE,
    contact_id   INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    position     INTEGER NOT NULL,
    PRIMARY KEY (recurring_id, contact_id)
);
CREATE TABLE recurring_ticket_cis (
    recurring_id INTEGER NOT NULL REFERENCES recurring_tickets(id) ON DELETE CASCADE,
    ci_id        INTEGER NOT NULL REFERENCES cis(id) ON DELETE CASCADE,
    position     INTEGER NOT NULL,
    PRIMARY KEY (recurring_id, ci_id)
);
