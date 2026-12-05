-- Session tokens are now stored as their SHA-256 (auth/session.rs), so a
-- copy of the database can't be used to sign in. Existing sessions hold
-- plain tokens that can't be converted here, so everyone signs in once more.
DELETE FROM sessions;
