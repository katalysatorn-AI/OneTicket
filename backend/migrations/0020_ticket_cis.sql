-- The CIs a ticket is about, in the order they were added. A ticket can
-- name several CIs and a CI can be on many tickets. Retired CIs can't be
-- added (the app checks), and a CI linked to open tickets can't be retired.
CREATE TABLE ticket_cis (
    ticket_id  INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    ci_id      INTEGER NOT NULL REFERENCES cis(id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    PRIMARY KEY (ticket_id, ci_id)
);
CREATE INDEX idx_ticket_cis_ci ON ticket_cis(ci_id);
