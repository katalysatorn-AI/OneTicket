-- The built-in system user: the author of tickets OneTicket opens by itself
-- (webhooks, URL checks), instead of the admin who set them up. It is hidden
-- everywhere (user lists, pickers, groups, search) and can never sign in: it
-- has no password, no email and no identities, and the app refuses to
-- change it. Its username contains a space, which real usernames can't, so
-- it can't clash with an existing user.
ALTER TABLE users ADD COLUMN is_system INTEGER NOT NULL DEFAULT 0;
INSERT INTO users (username, display_name, auth_provider, is_system)
VALUES ('OneTicket system', 'OneTicket', 'system', 1);
