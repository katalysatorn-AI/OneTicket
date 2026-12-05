-- Knowledge base folders (kb.rs): articles live in nested folders, shown as
-- a tree beside the articles. Categories from 0047 become folders. Also adds
-- the default articles about using OneTicket (staff) and the service portal
-- (everyone); they can be changed or deleted like any other.
CREATE TABLE kb_folders (
    id         INTEGER PRIMARY KEY,
    name       TEXT    NOT NULL,
    parent_id  INTEGER REFERENCES kb_folders(id) ON DELETE RESTRICT,
    position   INTEGER NOT NULL DEFAULT 0,
    created_at TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX kb_folders_parent ON kb_folders (parent_id);

ALTER TABLE kb_articles ADD COLUMN folder_id INTEGER REFERENCES kb_folders(id) ON DELETE RESTRICT;
-- Where an article sits among its folder's articles.
ALTER TABLE kb_articles ADD COLUMN position INTEGER NOT NULL DEFAULT 0;

INSERT INTO kb_folders (name) SELECT DISTINCT category FROM kb_articles WHERE category <> '';
UPDATE kb_articles SET folder_id = (SELECT f.id FROM kb_folders f WHERE f.name = kb_articles.category AND f.parent_id IS NULL)
 WHERE category <> '';
ALTER TABLE kb_articles DROP COLUMN category;
CREATE INDEX kb_articles_folder ON kb_articles (folder_id);


INSERT INTO kb_folders (name, position) VALUES ('Using OneTicket', 100);
INSERT INTO kb_folders (name, parent_id, position) VALUES ('Tickets', (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1), 0);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Tickets: the basics', 'OneTicket has **one kind of ticket** for everything: incidents, requests and tasks alike.

- Every ticket has a number like `TICK00042`, a short description, a long description (markdown), a status, a priority, contacts, and optionally an assignment group, an assignee and configuration items (CIs).
- **Statuses:** *Open*, *In progress*, *Blocked*, *Resolved* and *Closed*.
- Open a ticket with **New ticket** on the ticket list. Fill in the short description, who is affected and how badly (that sets the priority), and the contact.
- Everything you change is saved straight away and shows in the ticket''s **History**, with who changed it and when.
- Other people''s changes appear live, and the ticket shows who else is looking at it or writing a note.

See also: *Notes, public notes and emails*, *Priority, SLAs and due dates*.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Tickets' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 0);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Notes, public notes and emails', 'Add notes in the box at the top of a ticket''s **History**.

- An **internal note** stays inside OneTicket.
- A **public note** is also emailed to the ticket''s contacts, and shows on the service portal. The hint next to *Public note* says who will get it before you post.
  - When the service portal''s address is set, each contact gets their own email with a single-use link to see the ticket and reply.
  - The note shows whether the email was sent, failed (with the reason) or wasn''t sent.
- Notes are **markdown**: bold, lists, links, code and tables, formatted as you type. **Ctrl+B** and **Ctrl+I** toggle bold and italic.
- **Paste or drop an image** to add it; **📎 Attach files** adds any file, which also goes with a public note''s email.
- Type **@** to mention someone: they get a notification.
- **Insert response** adds a canned response; **Insert article** links a knowledge base article.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Tickets' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 1);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Assignment, groups and notifications', 'A ticket can be assigned to an **assignment group** and to an **assignee** in that group.

- Admins mark groups as assignment groups and can set a default group for new tickets.
- The **bell** in the top bar shows your notifications. You''re notified when someone else assigns a ticket to you or your group, adds a note to or changes the status of a ticket you opened, are assigned to or **watch**, or **@mentions** you.
- **☆ Watch** on a ticket follows it, so you get its notifications too.
- Your own changes never notify you. Opening a ticket marks its notifications read.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Tickets' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 2);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Priority, SLAs and due dates', 'Every ticket has **users affected** (one person, a team, a site, everyone) and **degradation** (minor, degraded, partly unusable, completely down). A matrix in *Settings › Tickets* turns the pair into a **priority**, P1 (highest) to P4.

- In *suggested* mode you can still pick another priority; in *automatic* mode the matrix always decides.
- Each priority has a **respond within** and **resolve within** target (SLA). The due date comes from the resolve target.
- A ticket is *On track*, *Due soon* or *Overdue*, and once done *Met* or *Missed*. The **Due** column and the SLAs table on the ticket show it.
- The assignee (or else the group) is notified once when a ticket is due soon and once when it''s overdue.
- *Change due date* sets a date by hand.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Tickets' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 3);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Parent and child tickets', 'Tickets **cascade**: a ticket can have one parent and any number of children, to any depth. Use the *Child tickets* and *Parent tickets* tabs to see them or open a new one on either side.

- A new parent goes between the ticket and its current parent, so the chain never breaks.
- **Resolve rules** (on the *Child tickets* tab):
  - *When this ticket is resolved, resolve its child tickets.*
  - *When all child tickets are resolved or closed, resolve this ticket.*
- Use a parent for an outage that many people report: link their tickets as children, and resolving the parent resolves them all.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Tickets' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 4);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Resolved and closed', 'You set a ticket to **Resolved**, never to *Closed*.

- A resolved ticket **closes by itself** after a number of days (7 by default, set in *Settings › Tickets*). The ticket says when.
- Reopening it before then (any other status) cancels that.
- A **closed** ticket is read-only: if the problem comes back, open a new ticket.
- So *resolved* means "fixed, unless it comes back", while *closed* is final.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Tickets' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 5);
INSERT INTO kb_folders (name, parent_id, position) VALUES ('Finding work', (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1), 1);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Search and filters', 'The search box in the top bar (**Ctrl+K** or **/**) searches tickets, notes, contacts, CIs and more.

- Words match fuzzily, every word has to match, `"quoted phrases"` must appear as written and `-word` leaves things out.
- A number like `42`, `TICK00042` or `CI00042` jumps straight to it.
- **Filters** are written inline, e.g. `is:open group:"Service desk" assigned:none` or `priority:p1,p2 after:7d`. Useful ones: `status:`, `priority:`, `is:open`, `is:mine`, `is:overdue`, `assigned:`, `contact:`, `group:`, `ci:`, `parent:`, `after:` and `before:`. Put `-` in front to negate one.
- **Enter** opens the search page, with tabs, filter chips and *Save as queue*.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Finding work' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 0);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Queues', 'A **queue** is a saved ticket search, listed beside the ticket list with how many tickets it holds.

- Make one with **+ New queue**, or **Save as queue** on the search page.
- Define it with the simple fields, or with search filters such as `is:open assigned:none`.
- `assigned:me` shows each person their own tickets.
- Share a queue with people or groups. Only its creator or an admin can change it.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Finding work' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 1);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Bulk edit', 'Change many tickets at once from the ticket list or a queue.

1. Tick the tickets (or the box at the top for the whole page).
2. In the bar that appears, pick a status, priority, group or assignee.
3. **Apply**, and confirm.

Each ticket changes on its own, exactly as if you edited it, with the same checks, history and notifications. Tickets that can''t change (for example closed ones) are listed with the reason and stay selected.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Finding work' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 2);
INSERT INTO kb_folders (name, parent_id, position) VALUES ('Working faster', (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1), 2);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Canned responses', 'Saved note texts you insert with **Insert response** on the note form.

- Keep your own in *Settings › Canned responses*; admins add shared ones for everyone.
- Placeholders are filled in from the ticket: `{contact}`, `{ticket}`, `{title}`, `{status}`, `{assignee}`, `{group}` and `{me}`.
- The text is added to the note, so you can still change it before posting.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Working faster' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 0);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('The knowledge base', 'The **Knowledge base** holds articles like this one, in folders.

- Any staff member can write and publish articles. The author or an admin can delete one.
- An article is a **draft** or **published**, and either for **everyone** (also on the service portal, once published) or **staff only**.
- **Insert article** on the note form links an article in a note. Articles for everyone link to the service portal, so the link works in emails too.
- On the service portal, people find articles under *Help articles*, and matching ones are suggested while they describe a request.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Working faster' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 1);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Files and images', '- **Images:** paste or drop them into a note or the long description. They show inline, and travel inline with public note emails.
- **Files:** add any file in the ticket''s **Attachments** card, or to a note with **📎 Attach files**. Files on a public note go with its email, and show on the service portal.
- Files are always downloaded, never opened in the browser. Admins set the size limit in *Settings › Tickets*.
- Whoever added a file, or an admin, can remove it, except on a closed ticket.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Working faster' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 2);
INSERT INTO kb_folders (name, parent_id, position) VALUES ('Contacts and the service portal', (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1), 3);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Contacts', 'A **contact** is the person affected by a ticket, or who called about it: a name and an email address.

- Every user is also a contact. Contacts without a user (callers) never sign in.
- Public notes are emailed to a ticket''s contacts.
- **Send an access link** under a ticket''s contacts emails that contact a single-use link: they can read the ticket''s public notes and reply for a day, without an account.
- Emails to OneTicket''s mailbox (if *Email in* is set up) make the sender a contact.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Contacts and the service portal' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 0);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('The service portal', 'The **service portal** is a simpler site where people raise and follow their own requests.

- They raise a request from a form that admins set up (*Settings › Service portal*), or a general request.
- They see their tickets with public notes only, and can reply and add files. Replies show as public notes.
- *Help articles* lists published articles for everyone.
- Contacts without an account can open a ticket through an access link from an email.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Contacts and the service portal' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 1);
INSERT INTO kb_folders (name, parent_id, position) VALUES ('Administration', (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1), 4);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Email in', '*Settings › Email in* lets OneTicket read a mailbox over IMAP.

- A **new email** opens a ticket: the subject is the title, the sender becomes the contact, and attachments become the ticket''s files.
- A **reply** with a ticket number in the subject adds a note: public if the sender is a contact on the ticket, internal otherwise. A reply to a closed ticket opens a follow-up.
- Auto-replies, bounces, mailing lists and OneTicket''s own emails are ignored.
- **Check now** reads the mailbox straight away, and the page lists the latest emails and what happened to them.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Administration' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 0);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Outgoing webhooks', '*Settings › Outgoing webhooks* posts ticket events to **Slack**, **Discord**, **ntfy** or any URL as **JSON**.

- Events: a ticket is opened, its group or assignee changes, its status changes, or it is due soon or overdue.
- Each webhook can be limited to one group and to a priority (for example only P1 and P2).
- JSON posts can be signed with a secret (`X-OneTicket-Signature`).
- **Send test** posts a made-up event. Each webhook shows its last result.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Administration' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 1);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('API tokens', 'Scripts and integrations use an **API token** instead of signing in: send `Authorization: Bearer ot_…`.

- Make one in *Settings › API tokens*. It is shown **once**, so copy it then.
- A personal token acts as you, with your rights. Admins can make **service accounts** whose tokens act as a separate user.
- Every token expires (30 days to 2 years). Revoke one any time; admins see and revoke every token.
- Only admins and members of groups allowed to make tokens can create them.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Administration' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 2);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Health checks and CIs', '- **Configuration items (CIs)**, `CI00001`, are the services, servers and other things tickets are about. Link them to tickets with the CI field, and search with `ci:`.
- **Health checks** (*Settings › Health checks*) watch services: URL checks, or webhooks from Pangolin, Uptime Kuma or anything else.
- When a service goes down, OneTicket opens an outage ticket (everyone, completely down: P1), and resolves it when the service is back.', 'published', 'internal', (SELECT id FROM kb_folders WHERE name = 'Administration' AND parent_id = (SELECT id FROM kb_folders WHERE name = 'Using OneTicket' AND parent_id IS NULL ORDER BY id DESC LIMIT 1) ORDER BY id DESC LIMIT 1), 3);

INSERT INTO kb_folders (name, position) VALUES ('Getting help', 101);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('How to raise a request', '1. Open the **service portal** and sign in.
2. Pick the form that fits what you need, or **General request** if none does.
3. Describe the problem: what happened, what you need, and anything you''ve tried. Say how many people are affected and how badly.
4. Press **Send**.

You''ll see your request''s number, like `TICK00042`. Keep it handy if you contact the service desk.

Before you send a general request, look at the help articles suggested under its title: one of them might solve it straight away.', 'published', 'public', (SELECT id FROM kb_folders WHERE name = 'Getting help' AND parent_id IS NULL ORDER BY id DESC LIMIT 1), 0);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Following your requests and replying', '- **My tickets** lists your requests, newest update first: the open ones and the ones that are done.
- Open one to see its status and every update from the service desk.
- To add information or answer a question, write in **Add a reply** and press **Send**. You can attach files, such as screenshots or logs, with **📎 Attach files**.
- When your request is resolved, it closes by itself after a few days. If the problem comes back after that, raise a new request.', 'published', 'public', (SELECT id FROM kb_folders WHERE name = 'Getting help' AND parent_id IS NULL ORDER BY id DESC LIMIT 1), 1);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Opening a link from an email', 'When the service desk writes to you about a request, the email can include a link: **See this ticket and reply**.

- The link works **once**, within 7 days, and opens your request without signing in.
- You can then read the updates and reply for one day.
- If the link says it has already been used or has expired, reply to the email or ask the service desk for a new link.', 'published', 'public', (SELECT id FROM kb_folders WHERE name = 'Getting help' AND parent_id IS NULL ORDER BY id DESC LIMIT 1), 2);
INSERT INTO kb_articles (title, body, status, audience, folder_id, position) VALUES
    ('Finding answers in help articles', '**Help articles** on the service portal answer common questions and walk you through common fixes.

- Browse them by folder, or search with a few words, like `vpn drops` or `printer jams`.
- Still stuck? **Raise a request**, and mention which article you tried.', 'published', 'public', (SELECT id FROM kb_folders WHERE name = 'Getting help' AND parent_id IS NULL ORDER BY id DESC LIMIT 1), 3);
