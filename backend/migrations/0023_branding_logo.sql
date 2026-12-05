-- An uploaded logo for the top-left, next to the title. NULL: the default,
-- a rounded square with the first letter of the site's domain (drawn by the
-- browser). logo_updated_at changes with every upload, so the logo's URL
-- changes too and browsers can cache it forever.
ALTER TABLE branding ADD COLUMN logo BLOB;
ALTER TABLE branding ADD COLUMN logo_type TEXT;
ALTER TABLE branding ADD COLUMN logo_updated_at TEXT;
