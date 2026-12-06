# Knowledge base

The **Knowledge base** (main menu) holds markdown articles, numbered `KB00001`, in nested folders. Staff use it to answer questions and link articles in notes; published articles for everyone also show on the [service portal](11-service-portal.md) as *Help articles*.

## Articles

Each article has a title, a markdown text, a folder (or none, at the top) and two settings:

- **Status:** *Draft* (staff only, wherever the audience) or *Published*.
- **Who can read it:** *Everyone* (also on the service portal, once published) or *Staff only*.

Any staff member can write, change and publish articles. The author or an admin can delete one. Articles can't hold images yet: the editor says so when one is pasted.

## Folders and the sidebar

The page has a **folder tree** on the left: folders open and close, and which ones are open is remembered per browser. Drafts are marked *(draft)* and staff-only articles 🔒.

- Opening a folder shows its folders and articles, *New article* (in that folder) and *New folder* (inside it).
- *Rename or move* changes a folder's name or the folder it's in. A folder can't move into itself or one of its own folders.
- Only an **empty** folder can be deleted: move or delete what's in it first.
- An article's folder is picked in its editor.

## Search

The search box on the Knowledge base page searches every article, with a *Published* / *Drafts* filter:

- every word must appear in the title or text, and title matches come first;
- an article's number (`KB00003`) finds that article;
- results show each article's folder and the start of its text.

## Linking articles from notes

**Insert article** on a ticket's note form searches published articles and adds a markdown link, `[KB00003: Title](url)`:

- a published article for **everyone** links to the article on the service portal when `PORTAL_PUBLIC_URL` is set, so the link works in public note emails and on the portal;
- anything else links to the article in OneTicket, for staff.

## On the service portal

*Help articles* in the portal's menu shows the same folder tree and search, but only **published articles for everyone** and the folders that lead to them. Anything else is `404` there.

While someone types the short description of a **general request**, up to three matching articles are suggested under it, so they may not need to send it.

## Default articles

OneTicket comes with 22 published articles (added by migration 0048, also to existing installs). They're ordinary articles: change, move or delete them as you like.

- **Using OneTicket** (staff only): *Tickets* (the basics, notes and emails, assignment and notifications, priority and SLAs, parent and child tickets, resolved and closed), *Finding work* (search, queues, bulk edit), *Working faster* (canned responses, the knowledge base, files and images), *Contacts and the service portal*, and *Administration* (email in, outgoing webhooks, API tokens, health checks and CIs).
- **Getting help** (everyone): how to raise a request, following requests and replying, opening a link from an email, and finding answers in help articles.
