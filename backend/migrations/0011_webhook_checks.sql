-- Webhook health checks: another system (e.g. Pangolin's alerting) calls
-- OneTicket when a service goes down or comes back. Each webhook has a
-- secret URL; each service it reports on is tracked separately, with at
-- most one open ticket, because the caller can't know ticket numbers.
CREATE TABLE webhooks (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    name             TEXT    NOT NULL,
    -- The secret in the webhook's URL, /api/webhooks/<token>.
    token            TEXT    NOT NULL UNIQUE,
    enabled          INTEGER NOT NULL DEFAULT 1,
    -- Tickets the webhook opens are opened in this admin's name.
    created_by       INTEGER REFERENCES users(id) ON DELETE SET NULL,
    last_received_at TEXT,
    created_at       TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at       TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

-- A service a webhook has reported on, keyed by what the caller calls it
-- (for Pangolin, the kind and name: "resource:plex").
CREATE TABLE webhook_services (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    webhook_id       INTEGER NOT NULL REFERENCES webhooks(id) ON DELETE CASCADE,
    service_key      TEXT    NOT NULL,       -- lowercase, used for matching
    name             TEXT    NOT NULL,       -- as last reported, for display
    state            TEXT    NOT NULL CHECK (state IN ('up', 'down')),
    last_status      TEXT,                   -- the caller's word: offline, unhealthy, ...
    last_message     TEXT,
    last_event_at    TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    state_changed_at TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    -- The ticket for the current outage, if any.
    ticket_id        INTEGER REFERENCES tickets(id) ON DELETE SET NULL,
    UNIQUE (webhook_id, service_key)
);

-- Recent calls to each webhook and what OneTicket did with them, so an
-- admin can see why something did or didn't open a ticket. Only the latest
-- few per webhook are kept.
CREATE TABLE webhook_events (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    webhook_id   INTEGER NOT NULL REFERENCES webhooks(id) ON DELETE CASCADE,
    received_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    service      TEXT,
    status       TEXT,
    outcome      TEXT    NOT NULL,           -- what happened, in words
    ticket_id    INTEGER REFERENCES tickets(id) ON DELETE SET NULL,
    payload      TEXT                        -- the body, cut to a few KB
);
CREATE INDEX idx_webhook_events_webhook ON webhook_events(webhook_id, id);
