-- Queues: saved ticket queries (search syntax, e.g. `is:open group:"Service
-- desk"`). Anyone can make one; its owner can share it with users and groups.
CREATE TABLE queues (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT    NOT NULL,
    query       TEXT    NOT NULL,
    -- NULL once the owner is deleted; admins can still edit it then.
    owner_id    INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX idx_queues_owner ON queues(owner_id);

-- Who else sees a queue: each row names one user or one group.
CREATE TABLE queue_shares (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    queue_id  INTEGER NOT NULL REFERENCES queues(id) ON DELETE CASCADE,
    user_id   INTEGER REFERENCES users(id)  ON DELETE CASCADE,
    group_id  INTEGER REFERENCES groups(id) ON DELETE CASCADE,
    CHECK ((user_id IS NULL) <> (group_id IS NULL))
);
CREATE UNIQUE INDEX idx_queue_shares_user  ON queue_shares(queue_id, user_id)  WHERE user_id IS NOT NULL;
CREATE UNIQUE INDEX idx_queue_shares_group ON queue_shares(queue_id, group_id) WHERE group_id IS NOT NULL;
CREATE INDEX idx_queue_shares_user_id  ON queue_shares(user_id);
CREATE INDEX idx_queue_shares_group_id ON queue_shares(group_id);
