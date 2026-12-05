-- Configuration items (CIs): the things tickets are about (servers,
-- services, applications, laptops, ...). One CI type, like tickets: what a
-- CI is comes from its kind, a name from an admin-managed list. CIs cascade
-- like tickets: at most one parent, any number of children.
CREATE TABLE ci_kinds (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    created_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO ci_kinds (name) VALUES ('Service'), ('Application'), ('Server'), ('Network device'), ('Laptop');

CREATE TABLE cis (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_id       INTEGER REFERENCES cis(id) ON DELETE SET NULL,
    name            TEXT    NOT NULL,
    -- A kind in use can't be deleted (the app says how many CIs use it).
    kind_id         INTEGER REFERENCES ci_kinds(id) ON DELETE RESTRICT,
    status          TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'maintenance', 'retired')),
    -- Members of the owner group can edit the CI; admins can edit any.
    owner_group_id  INTEGER REFERENCES groups(id) ON DELETE SET NULL,
    contact_id      INTEGER REFERENCES contacts(id) ON DELETE SET NULL,
    description     TEXT    NOT NULL DEFAULT '',
    created_at      TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at      TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX idx_cis_parent ON cis(parent_id);
CREATE INDEX idx_cis_kind ON cis(kind_id);
CREATE INDEX idx_cis_owner_group ON cis(owner_group_id);

-- Free key/value details (IP address, serial number, location, ...), in the
-- order they were entered.
CREATE TABLE ci_attributes (
    ci_id     INTEGER NOT NULL REFERENCES cis(id) ON DELETE CASCADE,
    key       TEXT    NOT NULL COLLATE NOCASE,
    value     TEXT    NOT NULL,
    position  INTEGER NOT NULL,
    PRIMARY KEY (ci_id, key)
);
