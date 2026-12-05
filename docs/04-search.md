# Search

The search box in the top bar (**Ctrl+K**, or **/**) searches everything: tickets, notes, contacts and users, plus groups, health checks and settings pages for admins.

- It shows the top 5 matches as you type.
- **Enter** or *Search for more* opens the search page, with tabs per kind, removable filter chips, an *Add filter* menu and paging.
- The query is in the URL (`/search?q=...`), so a search can be bookmarked or shared.

## Matching

- Words match fuzzily: a typo or two, part of a word, or letters in order (`tkdsc` finds "ticket description") still match, and better matches rank higher.
- Every word has to match.
- `"quoted phrases"` must appear as written.
- `-word` leaves out anything containing it.
- A ticket or CI number (`42`, `TICK00042`, `CI00042`) jumps straight to it; a bare number finds both the ticket and the CI with that number.

## Filters

Filters are written inline. Typing a filter name and a colon offers its values.

| Filter | Example | Matches |
|---|---|---|
| `type:` | `type:note` | ticket, note, contact, user, group, monitor, ci, page |
| `status:` | `status:open,blocked` | ticket status (a comma means "or") |
| `priority:` (`prio:`) | `priority:1`, `priority:p1,p2` | ticket priority, 1–4 or P1–P4 |
| `is:` | `is:open`, `is:done`, `is:mine`, `is:unassigned`, `is:overdue`, `is:due_soon`, `is:public` | open = not resolved/closed; overdue = past its [SLA due date](02-tickets.md#slas-and-due-dates); due_soon = past the warning share, or overdue; public/internal for notes |
| `assigned:` | `assigned:blair`, `assigned:me`, `assigned:none` | the assignee, by username or (part of) their name or email |
| `by:` | `by:sam` | who opened the ticket or wrote the note |
| `contact:` | `contact:"Ann Lee"` | any of the ticket's contacts, by name or email |
| `group:` | `group:"Service desk"`, `group:none` | the ticket's assignment group, by name (`team:` works too) |
| `ci:` | `ci:CI00003`, `ci:Plex`, `ci:none` | any of the ticket's [CIs](10-cis.md), by ID or name (`asset:` works too) |
| `cikind:` | `cikind:server` | tickets about a CI of that kind. (`kind:` is taken: it means `type:`) |
| `parent:` | `parent:TICK00012`, `parent:none` | child tickets of a ticket; `none` for top-level tickets |
| `after:` / `before:` | `after:2026-11-01`, `after:7d`, `before:today` | when it was created |

- Put `-` in front of a filter to negate it (`-is:done`).
- Ticket filters also apply to notes, through the note's ticket, and leave out the kinds they can't apply to (a contact has no assignee).
- An unknown filter value is left out with a warning; an unknown filter name is searched as text.

To keep a search, use **Save as queue** at the top of the search page. It opens the [queue](02-tickets.md#queues) editor with the query filled in.
