-- A ticket can have several contacts (affected users / callers). Public
-- notes are emailed to all of them in one email.
CREATE TABLE ticket_contacts (
    ticket_id  INTEGER NOT NULL REFERENCES tickets(id)  ON DELETE CASCADE,
    contact_id INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    -- Order as added, so the first contact stays first.
    position   INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (ticket_id, contact_id)
);
CREATE INDEX idx_ticket_contacts_contact ON ticket_contacts(contact_id);

INSERT INTO ticket_contacts (ticket_id, contact_id, position)
SELECT id, contact_id, 0 FROM tickets WHERE contact_id IS NOT NULL;

-- tickets.contact_id is no longer used. Dropping it would mean rebuilding
-- the tickets table (it has a foreign key), so it stays, always NULL.
DROP INDEX idx_tickets_contact;
UPDATE tickets SET contact_id = NULL;
