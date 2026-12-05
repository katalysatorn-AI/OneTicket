-- Knowledge base (kb.rs): markdown articles, KB00001. Staff write them;
-- published articles meant for everyone also show on the service portal.
CREATE TABLE kb_articles (
    id          INTEGER PRIMARY KEY,
    title       TEXT    NOT NULL,
    body        TEXT    NOT NULL DEFAULT '',
    category    TEXT    NOT NULL DEFAULT '',
    -- draft: staff only, being written; published: done.
    status      TEXT    NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published')),
    -- public: also on the service portal (once published); internal: staff only.
    audience    TEXT    NOT NULL DEFAULT 'public' CHECK (audience IN ('public', 'internal')),
    created_by  INTEGER REFERENCES users(id) ON DELETE SET NULL,
    updated_by  INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX kb_articles_status ON kb_articles (status, audience);
