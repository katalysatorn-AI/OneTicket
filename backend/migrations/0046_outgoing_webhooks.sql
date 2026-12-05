-- Outgoing webhooks (hooks_out.rs): ticket events posted to Slack, Discord,
-- ntfy or any URL. Admins manage them in Settings. The URL (Slack and
-- Discord URLs are secrets) and the signing secret are encrypted with the
-- app's secret key and never sent back to the browser.
CREATE TABLE outgoing_webhooks (
    id            INTEGER PRIMARY KEY,
    name          TEXT    NOT NULL,
    enabled       INTEGER NOT NULL DEFAULT 1,
    format        TEXT    NOT NULL CHECK (format IN ('json', 'slack', 'discord', 'ntfy')),
    url_enc       TEXT    NOT NULL,
    -- Shown instead of the URL: its scheme and host.
    url_hint      TEXT    NOT NULL,
    -- JSON format only: HMAC-SHA256 of the body, in X-OneTicket-Signature.
    secret_enc    TEXT,
    -- Comma-separated: created, assigned, status, sla_warning, sla_breached.
    events        TEXT    NOT NULL,
    -- Only tickets in this group (NULL: any).
    group_id      INTEGER REFERENCES groups(id) ON DELETE CASCADE,
    -- Only tickets of this priority or more urgent (1 = P1; NULL: any).
    max_priority  INTEGER CHECK (max_priority BETWEEN 1 AND 4),
    last_sent_at  TEXT,
    last_status   TEXT,
    last_error    TEXT,
    created_at    TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

-- How far the dispatcher has read ticket_events. Starts at the latest
-- event, so history from before this migration is never sent.
CREATE TABLE outgoing_webhook_cursor (
    id             INTEGER PRIMARY KEY CHECK (id = 1),
    last_event_id  INTEGER NOT NULL
);
INSERT INTO outgoing_webhook_cursor (id, last_event_id) SELECT 1, COALESCE(MAX(id), 0) FROM ticket_events;
