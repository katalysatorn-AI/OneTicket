-- Service portal (portal.rs): every user is also a contact, and admins set
-- up forms ("canned tickets") that users raise tickets from.

-- Every user (except OneTicket's own system user) has a contact, kept in
-- step with the user's name and email. Contacts without a user stay, for
-- callers who never sign in.
ALTER TABLE contacts ADD COLUMN user_id INTEGER REFERENCES users(id) ON DELETE SET NULL;
CREATE UNIQUE INDEX contacts_user ON contacts (user_id) WHERE user_id IS NOT NULL;

-- Existing users: adopt the contact with the same email, else a new one
-- (without the email if another contact already has it).
UPDATE contacts SET user_id = (
    SELECT u.id FROM users u
    WHERE u.email IS NOT NULL AND u.email != '' AND lower(u.email) = lower(contacts.email) AND NOT u.is_system
    ORDER BY u.id LIMIT 1
) WHERE email IS NOT NULL;
INSERT INTO contacts (name, email, user_id)
SELECT COALESCE(NULLIF(u.display_name, ''), u.username),
       CASE WHEN u.email IS NOT NULL AND u.email != ''
             AND NOT EXISTS (SELECT 1 FROM contacts c WHERE lower(c.email) = lower(u.email)) THEN u.email END,
       u.id
FROM users u
WHERE NOT u.is_system AND NOT EXISTS (SELECT 1 FROM contacts c WHERE c.user_id = u.id);

CREATE TRIGGER users_contact_created AFTER INSERT ON users
WHEN NOT NEW.is_system
BEGIN
    UPDATE contacts SET user_id = NEW.id
    WHERE user_id IS NULL AND NEW.email IS NOT NULL AND NEW.email != '' AND lower(email) = lower(NEW.email);
    INSERT INTO contacts (name, email, user_id)
    SELECT COALESCE(NULLIF(NEW.display_name, ''), NEW.username),
           CASE WHEN NEW.email IS NOT NULL AND NEW.email != ''
                 AND NOT EXISTS (SELECT 1 FROM contacts c WHERE lower(c.email) = lower(NEW.email)) THEN NEW.email END,
           NEW.id
    WHERE NOT EXISTS (SELECT 1 FROM contacts c WHERE c.user_id = NEW.id);
END;

CREATE TRIGGER users_contact_updated AFTER UPDATE OF username, display_name, email ON users
WHEN NOT NEW.is_system
BEGIN
    UPDATE contacts SET
        name = COALESCE(NULLIF(NEW.display_name, ''), NEW.username),
        -- Only an email no other contact has; else keep the old one.
        email = CASE
            WHEN NEW.email IS NULL OR NEW.email = '' THEN NULL
            WHEN NOT EXISTS (SELECT 1 FROM contacts c WHERE lower(c.email) = lower(NEW.email) AND c.user_id IS NOT NEW.id)
                THEN NEW.email
            ELSE email END,
        updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
    WHERE user_id = NEW.id;
END;

-- Forms: each opens a ticket from templates filled with its variables.
CREATE TABLE portal_forms (
    id                   INTEGER PRIMARY KEY,
    name                 TEXT NOT NULL,
    -- Shown on the form's card and above the form.
    description          TEXT NOT NULL DEFAULT '',
    -- Groups forms in the catalogue, e.g. "Accounts".
    category             TEXT NOT NULL DEFAULT '',
    -- Templates: {{key}} is replaced by the variable's value, {{requester}}
    -- by the requester's name.
    title_template       TEXT NOT NULL,
    description_template TEXT NOT NULL DEFAULT '',
    -- Added as an internal note when the ticket is opened, if not empty.
    note_template        TEXT NOT NULL DEFAULT '',
    -- NULL: the default assignment group.
    assignment_group_id  INTEGER REFERENCES groups(id) ON DELETE SET NULL,
    impact               TEXT NOT NULL DEFAULT 'one',
    degradation          TEXT NOT NULL DEFAULT 'minor',
    enabled              INTEGER NOT NULL DEFAULT 1,
    position             INTEGER NOT NULL DEFAULT 0,
    created_at           TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

-- Who may use a form: members of any of these groups. No rows: everyone.
CREATE TABLE portal_form_groups (
    form_id  INTEGER NOT NULL REFERENCES portal_forms(id) ON DELETE CASCADE,
    group_id INTEGER NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    PRIMARY KEY (form_id, group_id)
);

-- CIs every ticket from the form gets.
CREATE TABLE portal_form_cis (
    form_id  INTEGER NOT NULL REFERENCES portal_forms(id) ON DELETE CASCADE,
    ci_id    INTEGER NOT NULL REFERENCES cis(id) ON DELETE CASCADE,
    position INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (form_id, ci_id)
);

-- The fields the requester fills in.
CREATE TABLE portal_form_variables (
    id       INTEGER PRIMARY KEY,
    form_id  INTEGER NOT NULL REFERENCES portal_forms(id) ON DELETE CASCADE,
    -- For {{key}} in the templates: letters, digits and _.
    key      TEXT NOT NULL,
    label    TEXT NOT NULL,
    kind     TEXT NOT NULL CHECK (kind IN ('text', 'textarea', 'choice', 'date', 'user', 'ci')),
    required INTEGER NOT NULL DEFAULT 0,
    -- For choice: a JSON array of the options.
    options  TEXT NOT NULL DEFAULT '[]',
    help     TEXT NOT NULL DEFAULT '',
    position INTEGER NOT NULL DEFAULT 0,
    UNIQUE (form_id, key)
);

-- Which form a ticket was raised from on the portal (NULL for the general
-- request), and whether it came from the portal at all.
ALTER TABLE tickets ADD COLUMN portal_form_id INTEGER REFERENCES portal_forms(id) ON DELETE SET NULL;
ALTER TABLE tickets ADD COLUMN from_portal INTEGER NOT NULL DEFAULT 0;

-- SLA first response (0037): a requester's own note on a portal ticket
-- isn't a response.
DROP TRIGGER tickets_sla_responded_note;
CREATE TRIGGER tickets_sla_responded_note AFTER INSERT ON ticket_notes
BEGIN
    UPDATE tickets SET responded_at = NEW.created_at
    WHERE id = NEW.ticket_id AND responded_at IS NULL
      AND NOT (from_portal AND created_by IS NEW.author_id);
END;
