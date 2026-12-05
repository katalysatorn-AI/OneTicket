-- Colours of History entries, set by admins in Settings > Personalisation:
-- public notes, internal notes and changes (edits). Each is a #rrggbb hex
-- code, or NULL for the default (public: the accent colour, internal:
-- amber, changes: violet).
ALTER TABLE branding ADD COLUMN colour_public TEXT;
ALTER TABLE branding ADD COLUMN colour_internal TEXT;
ALTER TABLE branding ADD COLUMN colour_change TEXT;
