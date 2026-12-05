-- Who may make personal API tokens (tokens.rs): admins, and members of a
-- group with this ("Members can create API tokens").
ALTER TABLE groups ADD COLUMN grants_tokens INTEGER NOT NULL DEFAULT 0;
