-- Per-instance personalisation, so environments (production,
-- non-production, ...) can be told apart. A single row (id = 1). A NULL
-- title means the default, "OneTicket". ONETICKET_TITLE in the environment
-- overrides it.
CREATE TABLE branding (
    id     INTEGER PRIMARY KEY CHECK (id = 1),
    title  TEXT
);
INSERT INTO branding (id) VALUES (1);
