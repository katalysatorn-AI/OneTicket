-- Images pasted into ticket notes. The note body (markdown) refers to an
-- image by its URL, /api/images/<token>; the token is random so image URLs
-- can't be guessed or enumerated. Public note emails carry the images inline,
-- so contacts never need to fetch them from OneTicket.
CREATE TABLE note_images (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    token        TEXT    NOT NULL UNIQUE,
    ticket_id    INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    uploaded_by  INTEGER REFERENCES users(id) ON DELETE SET NULL,
    content_type TEXT    NOT NULL,           -- image/png, image/jpeg, image/gif or image/webp
    data         BLOB    NOT NULL,
    created_at   TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX idx_note_images_ticket ON note_images(ticket_id);
