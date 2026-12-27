# Tickets

OneTicket has deliberately **only one ticket type**, to keep things simple for both the people raising tickets and the people resolving them.

Every ticket has a **short description**, a **long description**, any number of **contacts**, any number of **[CIs](06-cis.md)** (what the ticket is about), an optional **assignment group** and **assignee**, and a **status** (`open`, `in_progress`, `blocked`, `resolved`, `closed`). In the API these are `title`, `description`, `contacts` (`contact_ids` when saving), `assignment_group_id`, `assignee_id` and `status`. Nobody sets `closed` by hand; see [Resolved and closed](#resolved-and-closed). IDs look like `TICK00001`: at least five digits, always with at least one leading zero, so `TICK09999` is followed by `TICK010000`.

## The ticket list

The list loads one page at a time from the server, so it stays fast with tens of thousands of tickets.

- **Pager** under the table: `1–50 of 10,041`, first / previous / next / last page, and 25, 50, 100 or 200 per page.
- **Sorting:** click the ID, Short description, Priority or Status column header. Click it again to turn the order round.
- **Filters:** status, priority, *Top-level only*, and a filter box that takes [search syntax](07-search.md), for example `group:"Service Desk" assigned:me Berlin`. It applies once you stop typing. Problems with the filter (an unknown group, say) show above the table.
- **Last updated by:** who last changed the ticket or added a note, and how long ago (hover for the exact time). Automatic changes show what made them, e.g. `Health check` or `Auto-close`, as in History. Click the header to sort by last update.
- Your filters, sort and page size are saved and come back next time. A new filter or sort starts at page 1.
- **Home queue:** in *Settings → Preferences*, pick the queue that the logo and the site's address (`/`) open. Without one, or if the queue is gone or no longer shared with you, they open all tickets.

## History colours

A ticket's History shows three kinds of entry, each in its own colour:

| Entry | Default | |
|---|---|---|
| Public note | the accent colour | Sent to the ticket's contact |
| Internal note | amber | Seen by staff only |
| Change | violet | An edit: status, fields, assignment, links |

Admins can change the three under **Settings → Personalisation → History colours**. Each has a colour picker, a hex code and *Use default*, and a preview shows them before saving. The colours apply for everyone, mixed with the light or dark background.

## Live updates

The ticket list and the ticket page update by themselves. New tickets and changes appear without a page refresh, whether another user made them or a webhook or health check did.

On a ticket page only the parts that changed are updated: status, group, assignee, contacts, notes, child and parent tickets. Nothing you are typing is replaced:

- The short and long description are refreshed only while you aren't editing them. They are held back while either box has focus or has unsaved edits, and caught up when you click away.
- If someone else changes the description while you have unsaved edits, a notice says so. Saving replaces their version with yours, or **Load their version** discards your edits.
- A note you are writing is never touched.

How it works: the browser keeps a connection open to `/api/events`; if it drops, the browser reconnects and reloads what it shows. Behind a reverse proxy, the proxy must not buffer that response. OneTicket sends `X-Accel-Buffering: no` and a keep-alive every 20 seconds, which covers nginx, Traefik, Pangolin and Cloudflare.

If the connection drops, for example while OneTicket restarts for an update, the page reconnects by itself (retrying for up to 30 s at a time) and reloads what it shows once it is back. A tab that was in the background for a while also reloads when you return to it.

## Who else is here

When other people have the same ticket open, a line above the ticket shows each of them: *Blair is viewing*, *Blair is writing a note* or *Blair is editing the description*. You never see yourself; several tabs of one person count once.

- Typing in the note box, or in the short or long description, counts as writing. After 8 seconds without typing it goes back to viewing. Just clicking into a box doesn't count.
- While someone else writes a note, a hint under your note box says so. While someone else edits the description, a hint under it warns that saving may overwrite their changes, or theirs yours.
- Leaving the ticket or closing the tab removes you straight away. A tab that disappears without saying so (a laptop going to sleep) drops off after about 40 seconds.

This is kept in memory only, never in the database. After a restart it fills back in within 15 seconds.

## Bulk edit

Tick tickets in the ticket list or a queue (or the whole page) to open the **bulk bar**. It sets any of status, priority, assignment group (or none) and assignee (or unassigned); the assignee list follows the chosen group. **Apply** asks first.

Each ticket changes on its own, exactly as a single edit would, with the same checks, history, cascades, notifications and SLA triggers. A ticket that can't change (closed, assignee not in its group, priority set by the matrix) doesn't stop the others: the result says how many changed and why the rest didn't, and those stay selected. Global search results have no checkboxes; search in the ticket list's filter box instead. In automatic priority mode the bar has no Priority choice, since the matrix sets priorities.

## Queues

A **queue** is a saved filter: a name and a ticket query. Queues are listed beside the ticket list, under *All tickets*, each with how many tickets it holds now. Picking one shows its tickets, and they update live.

- Anyone can create a queue with **+ New queue**, or with **Save as queue** on the [search page](07-search.md).
- Define it with the **Simple** fields (status, group, assignee, contact, words, top-level only), or in **Search syntax** with any [search filter](07-search.md#filters), e.g. `is:open group:"Service desk" assigned:none`. The editor switches between the two while the query still fits the fields, and shows how many tickets match and any problems as you type.
- A queue is worked out for whoever looks at it: `assigned:me` (or *Me* in the Assignee field) shows each person their own tickets.
- **Sharing:** the queue's creator can share it with people and with groups. Group members see it for as long as they're in the group. Only the creator, or an admin, can edit or delete it; everyone else sees *shared by …*. If the creator's account is deleted, the queue stays, and admins can manage it.

## Priority

Every ticket has **users affected** (one person, a team, a site or department, everyone) and **degradation** (minor inconvenience, degraded or slow, partly unusable, completely down). A matrix in *Settings › Tickets* turns each pair into a **priority**, P1 (highest) to P4. An admin picks how it is set:

- **Suggested** (default): the matrix sets it, and whoever works the ticket can pick another. Changing users affected or degradation sets it from the matrix again.
- **Automatic:** it always follows the matrix and can't be changed by hand. Saving the settings in this mode brings every ticket that isn't closed in line.

Default matrix:

| Users affected | Minor | Degraded or slow | Partly unusable | Completely down |
|---|---|---|---|---|
| One person | P4 | P4 | P3 | P3 |
| A team | P4 | P3 | P3 | P2 |
| A site or department | P3 | P3 | P2 | P1 |
| Everyone | P3 | P2 | P1 | P1 |

Health-check outage tickets are *everyone, completely down*. Tickets from before 0.16.0 start as *one person, minor* (P4). The priority shows in ticket lists and queues, and `priority:` filters search.

## SLAs and due dates

Each priority has two targets, set by admins under **Settings → Tickets → SLAs** (empty means none):

| Priority | Respond within | Resolve within |
|---|---|---|
| P1 | 15 min | 4 h |
| P2 | 1 h | 8 h |
| P3 | 4 h | 3 days |
| P4 | 1 day | 5 days |

These are the defaults. Times are calendar time from when the ticket was opened.

- **Due date:** every ticket's due date comes from its priority's resolve target and moves when the priority changes. *Change due date* on the ticket sets one by hand, which then stays; *Use the target* goes back. Hand-set due dates show in the history.
- **First response:** the first note, or the first move out of *open*.
- **States:** *On track*, *Due soon* (past the warning share, default 80 % of the time to the due date), *Overdue*, and once done *Met* or *Missed*. The response has its own: *Awaiting response*, *Response overdue*, *Responded in time*, *Responded late*.
- **Where:** a sortable **Due** column in ticket lists and queues; the due date under the priority; an **SLAs** table under the History (target, due, met at, time left or how early/late, state); search `is:overdue` and `is:due_soon`.
- **Notifications:** the assignee, or else the assignment group's members, is notified once when a ticket is due soon and once when it is overdue. A new due date or reopening starts them again.
- Saving the targets moves the dates of every ticket that isn't done, except due dates set by hand.

## Cascading

A ticket has at most one parent and any number of children, to any depth. The *Child tickets* and *Parent tickets* tabs on a ticket list them, and each tab can open a new ticket on that side.

A new parent is inserted between the ticket and its current parent, so nothing drops out of the chain: `TICK00001 › TICK00002` plus a new parent of TICK00002 becomes `TICK00001 › TICK00003 › TICK00002`.

## Resolved and closed

Resolvers set a ticket to **resolved**, never to **closed**: *Closed* isn't offered in the status list, and the API refuses it.

- A resolved ticket **closes by itself** a number of days after it was resolved: 7 by default, set by admins in *Settings › Tickets* (1–365). The ticket page says when it will close. Changing the setting applies to tickets already resolved too.
- Reopening it before then (any other status) cancels that; resolving it again starts the count again.
- When it closes, OneTicket adds a note saying so. Closing is checked every 10 minutes.
- A **closed ticket is read-only**: its fields, status, notes, images and links to other tickets can't be changed, and it can't get new child or parent tickets. If the problem comes back, open a new ticket. Health checks do this by themselves ([the outage rule](10-health-checks.md#when-a-service-goes-down-again)).

So *resolved* means "fixed, unless it comes back", while *closed* is final.

## Resolve rules

On a ticket's *Child tickets* tab, two tickboxes set how it resolves with its children:

- *When this ticket is resolved, resolve its child tickets.* Open children are resolved too, and their children if they have the same rule.
- *When all child tickets are resolved or closed, resolve this ticket.* This can carry on upwards if the grandparent has the same rule.

Both are off by default. Turning one on applies it straight away, and tickets that are already resolved or closed are left alone.

## History and notes

The **History** card on a ticket shows its notes and every change to it, **newest first**, with the box for adding a note at the top. *Show changes* (on by default, remembered per browser) can hide everything but the notes.

Each change shows who made it, when, and the old and new value. Recorded:

- opening the ticket, its short description and description (*Show change* shows the text before and after), status, assignment group, assignee, parent, and both resolve rules,
- contacts and CIs added, removed or moved in the list,
- child tickets added or removed (on the parent),
- whether a public note's email was sent or failed.

Who: the user who made the change. Changes OneTicket makes itself say how: e.g. *Webhook "Pangolin"*, *URL check "Plex"*, *Auto-close*. Changes made by the [resolve rules](#resolve-rules) show the user whose change set them off, *via Resolve rules*. Changes with no one behind them (e.g. a deleted user taken off tickets) show as *OneTicket*.

History is recorded from 0.14.0 on. For older tickets it starts with when they were opened, their notes, children and note emails; earlier field changes weren't recorded.

## Notes

Add notes at the top of a ticket's History card.

- **Internal notes** stay inside OneTicket.
- A **public note** is also emailed to the ticket's [contacts](03-contacts.md), as plain text and HTML, between the greeting and signature set in *Settings › Public note email*, with the note's files attached (up to 20 MB in all; files past that are named on the note).
  - With `PORTAL_PUBLIC_URL` set, **each contact gets their own email** with a single-use [access link](03-contacts.md#access-links) to see the ticket and reply; `{name}` in the greeting is that contact. If some sends fail, the note is *Emailed* and names them.
  - Without it, it is **one email with every contact in To**, so they can see who else got it; `{name}` becomes e.g. "Ann and Bob".
  Contacts without a usable email address are left out, and the note names them. The note is always saved; the email is sent in the background and the note shows whether it was *Emailed*, *Email failed* (with the mail server's error) or *Not emailed* (no contacts, none with an email address, or SMTP turned off). The hint next to *Public note* says who the email will go to before you post.

## Email in

With *Settings › Email in*, OneTicket reads a mailbox over IMAP (TLS, or none on a trusted network), every 1–60 minutes. Only unread emails are read; each is marked read once handled, and recorded by Message-ID so it is never handled twice (at most 50 per check).

- **A new email opens a ticket:** the subject is its title, the text its description, the sender its contact, and its files the ticket's files. It goes to the group chosen there, or the default group.
- **A reply with a ticket number in the subject** (`TICK00001`, as OneTicket's own emails have) adds a note to that ticket, with its files:
  - from a contact on the ticket: a public note from the contact ("Name (contact)"), not emailed; followers are notified;
  - from anyone else: an internal note saying who sent it;
  - to a closed ticket: a new ticket that starts "Follow-up to TICK…".
- Quoted text ("On … wrote:", "-----Original Message-----", Outlook's From/Sent block, `>` lines) is left out of replies.
- **Senders who aren't contacts** become contacts, unless that's turned off; then their emails are ignored.
- **Ignored:** auto-replies (`Auto-Submitted`, `X-Autoreply`), bulk and list mail (`Precedence`, `List-Id`), bounces, and email from OneTicket's own SMTP from address. Files over the attachment limit are skipped and named.

The settings page lists the last 20 emails read and what came of each. STARTTLS and mail servers with a private CA aren't supported.

## Markdown and images

Notes and the long description are written in **markdown** (bold, italics, lists, links, code, tables; single line breaks are kept) in a single box that formats as you type, Obsidian-style: the markup (`**`, `#`, a link's URL) shows only on the line you're editing.

- Task boxes can be ticked in place.
- Ctrl+B / Ctrl+I toggle bold and italic; Ctrl/Cmd+click opens a link.
- Raw HTML is shown as text.

**Paste or drop an image** (PNG, JPEG, GIF or WebP, up to 10 MB) into a note or the long description of an existing ticket to upload it to the ticket and insert it at the cursor. Images are served only to signed-in users. A public note email carries its images inline, so the contact sees them without signing in; the plain-text part of the email is the note's markdown.

## Assignment groups

A ticket can be assigned to an **assignment group** (a team), and then to one of its members. Any group can be an assignment group: an admin ticks *Assignment group* on it in *Settings › Groups* ([groups](09-users-groups-settings.md)). Membership works as for every group, by hand or from SSO group mappings, and a user can be in several groups.

- Pick the group with the *Group* picker on a ticket, or when creating one. The *Assignee* list then shows only that group's members, and OneTicket refuses anyone else. Without a group, any active user can be assigned.
- Changing the group unassigns an assignee who isn't a member of the new group.
- A group that stops being an assignment group stays on the tickets that have it, but can't be picked any more.
- **Default assignment group:** an admin can pick one in *Settings › Tickets*. A new ticket gets it when nobody chooses a group: the new-ticket form starts with it selected (choose *None* to create a ticket without a group), and tickets opened by [health checks](10-health-checks.md) and webhooks get it too. It is ignored while the group isn't an assignment group, and cleared if the group is deleted.
- The ticket list has a *Group* column.
- **Auto-assign:** an assignment group can assign its tickets itself (on the group's page in *Settings › Groups*). When a ticket gets the group and no assignee, it goes to an active member straight away:
  - *Round robin:* members take turns.
  - *Fewest open tickets:* the member with the fewest open (not resolved or closed) tickets; on a tie, whoever's turn it is.

  This applies to new tickets, new parent tickets, tickets moved to the group, and tickets opened by health checks, webhooks and CI tasks. Choosing *no assignee* on a ticket keeps it unassigned. Deactivated members are never picked. The assignee gets the usual assignment email and notification when a person's change caused it.

## Assignment emails

Assignment emails go through the SMTP server in *Settings*:

- When a ticket gets a **new assignee** (on creation, including a new child or parent ticket, or later), the assignee is emailed.
- When a ticket gets a **new assignment group and no assignee**, every member of the group is emailed.

The email says who assigned it and gives the status, group, contacts, parent, the description (rendered from markdown, with pasted images) and a link to the ticket when `PUBLIC_URL` is set.

Nothing is sent to someone when:

- they made the change themselves;
- they have no email address or are deactivated;
- SMTP is off;
- they have turned assignment emails off in *Preferences*.

The email is sent in the background and never holds up or fails saving the ticket.

## Attachments

Attach any file (logs, PDFs, …) to a ticket in its **Attachments** card (*Add files*, several at once), or to a note with **📎 Attach files** in the note form; a note's files are shown under it.

- Files are always **downloaded**, never shown inline (`Content-Disposition: attachment`, `nosniff`, a sandboxing CSP), so an uploaded HTML or SVG file can't run in OneTicket.
- File names are cleaned: no path, no control characters, at most 200 characters.
- Admins set the **size limit** in *Settings → Tickets* (1–100 MB, default 25), checked in the browser and on the server.
- Files are stored in the database, so they are encrypted and backed up with it.
- The uploader or an admin can remove a file, except on a closed ticket. Adding and removing files show in the history as *Attachment* changes.
- Files on **public notes** show on the service portal and the contact access page, as downloads. Portal replies can carry files; contacts with an access link can download files but not add them.

## Recurring tickets

Admins can have OneTicket open a ticket on a schedule, for example for monthly patching: *Settings → Recurring tickets → New recurring ticket*.

- **The ticket:** a short and long description, contacts, CIs, users affected, degradation and assignment group, as for any ticket. The priority follows the matrix. Without a group it gets the default assignment group.
- **The schedule:** every so many days, weeks (on the weekdays you pick) or months (on a day of the month), at a local time in a time zone. *Every 2 weeks* counts from the start date. Day 31 means the last day in shorter months. A 09:00 ticket stays at 09:00 when the clocks change.
- **Placeholders** in both descriptions: `{{date}}` (2026-12-28), `{{month}}` (December 2026), `{{week}}` (2026-W53) and `{{year}}`, for the date the ticket is due.

The list shows the next dates and the last ticket. **Open now** opens a ticket straight away without changing the schedule. Untick **On** to pause; turning it on again continues from the next date.

Good to know:

- Tickets are opened by *OneTicket*, and the History says *Recurring ticket*. The group is notified and auto-assignment applies as usual.
- If OneTicket was off when tickets were due, it opens **one** when it starts, not one for each date it missed.
- A CI that has been retired since is left out of new tickets.
- Deleting a recurring ticket keeps the tickets it opened.

## Canned responses

Saved note texts, kept in *Settings → Canned responses*. Everyone can keep **personal** responses, only for themselves; **shared** responses are for everyone, and only admins make, change or delete them.

**Insert response** in a ticket's note form fills in the placeholders and adds the text after what's already written, so it can still be edited before posting:

- `{contact}` and `{contacts}` (falling back to "there"), `{ticket}`, `{title}`, `{status}`, `{assignee}`, `{group}` and `{me}`;
- unknown placeholders are left as typed.

Placeholders are filled in the browser; the API stores plain text.

## Reports

**Reports** in the main menu, for any signed-in staff user. Pick a period (two dates, both included, UTC) or a quick pick (last 7 or 30 days, this or last month, last 12 months):

- **Totals:** tickets opened and resolved, and mean and median time to resolve.
- **Open tickets by group and priority**, as of now. Each number links to the matching search (`is:open group:"…" priority:N`).
- **Time to resolve by priority**, for tickets resolved in the period.
- **Satisfaction:** [surveys](#satisfaction-surveys) sent and answered in the period, the response rate, the average rating, how many answers gave each rating, and the latest 50 comments with their tickets.
- **Tickets and outages per CI** for tickets opened in the period, the 25 busiest CIs. Outages are tickets marked *down*, as health checks open them.
- **Export tickets (CSV):** the period's tickets with number, title, status, priority, users affected, degradation, group, assignee, opener, opened, resolved and closed times, and hours to resolve. Fields starting with `= + - @` get a leading `'`, so spreadsheets don't run them as formulas.

Reports are computed on request.

## Satisfaction surveys

When an admin ticks *Send satisfaction surveys* (Settings › Tickets), OneTicket asks contacts how happy they are with the help they got:

- A ticket **without a parent** that is resolved gets a survey. Child tickets are not asked, so a cascade sends one email, not one per child.
- The email goes to the ticket's **first contact with an email address**. It links to the service portal (`<PORTAL_PUBLIC_URL>/s/…`), where the contact picks **1 to 5 stars** and can add a **comment** (up to 2000 characters), without signing in.
- The link works for **14 days**. Until then the contact can change their answer. It only opens the survey, never the ticket's notes.
- Each ticket is asked **once**. A ticket reopened and resolved again isn't asked a second time.
- Only tickets resolved **after** surveys were turned on are asked, so turning them on doesn't email contacts about old tickets.
- Surveys go out with the check for tickets to close, every 10 minutes. The ticket gets an internal note when its survey is sent. If the email fails, it is tried again at the next check.

The ticket page shows the answer (stars, comment and when) or that the survey is still open. [Reports](#reports) total the answers.

Surveys need [email](09-users-groups-settings.md#settings-pages) turned on and `PORTAL_PUBLIC_URL` set ([configuration](01-installation.md#configuration-env)); the setting can't be turned on without them.

## Notifications

The **bell** in the top bar shows how many unread notifications you have, and opens the latest 30. You are notified when someone else:

- assigns a ticket to you;
- assigns a ticket to one of your groups, with no assignee;
- adds a note to a ticket you opened or are assigned to (the list shows its first line);
- changes the status of a ticket you opened or are assigned to;
- adds a note to, or changes the status of, a ticket you **watch**;
- **mentions** you in a note.

OneTicket also notifies the assignee (or the group's members, with no assignee) when a ticket is [due soon or overdue](#slas-and-due-dates).

**Watching:** the **☆ Watch** button on a ticket follows it, so you get its note and status notifications like its creator and assignee; the ticket shows who is watching. Notes added on the service portal notify watchers too.

**@mentions:** type `@` in a note to pick a person from a dropdown (active users, matched by username or name), or type `@username` yourself. That person gets a *mention* notification instead of the ordinary note notification, so nobody gets two. Only active users count, matched without regard to case; email addresses and unknown names are ignored. Mentions only work in staff notes.

Your own changes never notify you, and deactivated users get nothing. Changes made by health checks and resolve rules don't notify anyone.

Clicking a notification opens its ticket. **Opening a ticket marks its notifications read**; *Mark all read* clears the rest. The bell updates live, in every tab you have open. Each user keeps their latest 200 notifications.
