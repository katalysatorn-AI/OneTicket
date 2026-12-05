-- OIDC provider settings are stored sealed with SECRET_KEY / secret.key
-- (crypto.rs), like the SMTP password: settings_enc holds the issuer URL,
-- client ID and secret, scopes, groups claim and the sign-in options as one
-- encrypted JSON value. Only what the public sign-in page shows (slug and
-- name) and whether the provider is enabled stay readable.
--
-- Existing providers are sealed by the app on its next start
-- (auth::oidc::seal_existing), which then blanks the old columns.
ALTER TABLE oidc_providers ADD COLUMN settings_enc TEXT;
