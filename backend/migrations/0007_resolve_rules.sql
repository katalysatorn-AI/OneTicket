-- Resolve rules, set on a parent ticket for its relationship with its
-- children:
--   resolve_children: resolving this ticket also resolves its open children.
--   resolve_when_children_done: once every child is resolved (or closed),
--   this ticket is resolved too.
-- Both are off by default, so nothing changes for existing tickets.
ALTER TABLE tickets ADD COLUMN resolve_children INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tickets ADD COLUMN resolve_when_children_done INTEGER NOT NULL DEFAULT 0;
