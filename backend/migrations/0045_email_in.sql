-- Email in (mail_in.rs): OneTicket reads a mailbox over IMAP. New emails
-- become tickets; replies naming a ticket (TICK00001 in the subject) become
-- notes on it. A single row (id = 1), edited by admins in Settings. The
-- password is encrypted with the app's secret key, as for SMTP.
CREATE TABLE mail_in_settings (
    id                 INTEGER PRIMARY KEY CHECK (id = 1),
    enabled            INTEGER NOT NULL DEFAULT 0,
    host               TEXT    NOT NULL DEFAULT '',
    port               INTEGER NOT NULL DEFAULT 993,
    tls_mode           TEXT    NOT NULL DEFAULT 'tls' CHECK (tls_mode IN ('none', 'tls')),
    username           TEXT    NOT NULL DEFAULT '',
    password_enc       TEXT,
    folder             TEXT    NOT NULL DEFAULT 'INBOX',
    interval_minutes   INTEGER NOT NULL DEFAULT 2 CHECK (interval_minutes BETWEEN 1 AND 60),
    -- New tickets from email go to this group (NULL: the default group in
    -- Settings › Tickets).
    group_id           INTEGER REFERENCES groups(id) ON DELETE SET NULL,
    -- Senders who aren't contacts yet: make a contact (1) or ignore the email (0).
    create_contacts    INTEGER NOT NULL DEFAULT 1,
    last_check_at      TEXT,
    last_check_error   TEXT,
    updated_at         TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO mail_in_settings (id) VALUES (1);

-- Every email read, by Message-ID, so one is never handled twice (e.g. if
-- marking it read failed), and what came of it, for the Settings page.
CREATE TABLE mail_in_messages (
    id           INTEGER PRIMARY KEY,
    message_id   TEXT    NOT NULL UNIQUE,
    from_address TEXT    NOT NULL DEFAULT '',
    subject      TEXT    NOT NULL DEFAULT '',
    -- 'ticket' (opened one), 'note' (added to one) or 'ignored'.
    outcome      TEXT    NOT NULL CHECK (outcome IN ('ticket', 'note', 'ignored')),
    ticket_id    INTEGER REFERENCES tickets(id) ON DELETE SET NULL,
    detail       TEXT,
    received_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX mail_in_messages_received ON mail_in_messages (received_at);
