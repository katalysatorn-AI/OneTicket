-- Health checks can say which CI they watch, so the tickets they open come
-- linked to it. A URL check names its CI directly.
ALTER TABLE monitors ADD COLUMN ci_id INTEGER REFERENCES cis(id) ON DELETE SET NULL;

-- A webhook service (e.g. Pangolin's "resource:plex") is linked to a CI by
-- name automatically (ci_source 'name': exactly one CI, not retired, has
-- the service's name), or by an admin ('manual', which always wins; a
-- manual link with no CI means "never link"). While it has no CI and isn't
-- manual, each call tries the name match again.
ALTER TABLE webhook_services ADD COLUMN ci_id INTEGER REFERENCES cis(id) ON DELETE SET NULL;
ALTER TABLE webhook_services ADD COLUMN ci_source TEXT CHECK (ci_source IN ('name', 'manual'));
