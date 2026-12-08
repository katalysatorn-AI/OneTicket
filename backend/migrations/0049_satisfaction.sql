-- Satisfaction surveys (satisfaction.rs). When surveys are on, a top-level
-- ticket that is resolved emails its first contact a link to rate the help
-- they got from 1 to 5, with an optional comment. One survey per ticket: a
-- reopened ticket that is resolved again is not asked a second time.
CREATE TABLE satisfaction_surveys (
    ticket_id   INTEGER PRIMARY KEY REFERENCES tickets(id) ON DELETE CASCADE,
    contact_id  INTEGER REFERENCES contacts(id) ON DELETE SET NULL,
    -- SHA-256 of the emailed token; the token itself is never stored.
    token_hash  TEXT    NOT NULL UNIQUE,
    sent_at     TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    -- The link can be used (and the answer changed) until then.
    expires_at  TEXT    NOT NULL,
    rating      INTEGER CHECK (rating BETWEEN 1 AND 5),
    comment     TEXT,
    answered_at TEXT
);
CREATE INDEX idx_satisfaction_answered ON satisfaction_surveys(answered_at);

-- Off by default, so existing installs don't start emailing contacts. Only
-- tickets resolved after surveys were turned on (survey_since) are asked.
ALTER TABLE ticket_settings ADD COLUMN survey_enabled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE ticket_settings ADD COLUMN survey_since TEXT;
