# OneTicket

A simple ticketing system built around **cascading tickets**. There is only one
ticket type: any ticket can spawn child tickets, which can spawn their own, to
any depth. Ticket IDs look like `TICK00001`: at least five digits, always with
at least one leading zero (`TICK012345` past `TICK09999`).

- **Backend:** Rust (axum, sqlx, SQLite, argon2id password hashing)
- **Frontend:** Vue 3 + Vite, served by the backend
- **Deploy:** one Docker container, one port (`8470`), meant to sit behind a reverse proxy

## Running

```sh
cp .env.example .env          # edit ADMIN_PASSWORD, ports, data dir
mkdir -p data && sudo chown 10001 data   # container runs as UID 10001
docker compose up -d --build
```

Open `http://localhost:8470` (or whatever `ONETICKET_PORT` is) and sign in with
the admin from `.env`. The admin is only created when the database has no users.

### Configuration (`.env`)

| Variable | Default | Purpose |
| --- | --- | --- |
| `ONETICKET_PORT` | `8470` | Host port the app is published on |
| `ONETICKET_DATA_DIR` | `./data` | Host directory holding `oneticket.db` |
| `ADMIN_USERNAME` / `ADMIN_PASSWORD` | – | Initial admin, first start only |
| `COOKIE_SECURE` | `true` | Keep `true` behind HTTPS; `false` only for plain-HTTP local testing |
| `SESSION_DAYS` | `30` | Login session lifetime |
| `PUBLIC_URL` | – | Public address, used for the OIDC callback URL |
| `SECRET_KEY` | generated | Base64 32-byte key that encrypts stored secrets (SMTP password). If unset, one is generated into `secret.key` in the data dir |
| `RUST_LOG` | `info` | Log level |

### Reverse proxy

Proxy everything to `http://<host>:8470`. The API is under `/api`, everything
else is the single-page app. Example (Caddy):

```
tickets.example.com {
    reverse_proxy localhost:8470
}
```

## Authentication

Auth is pluggable (`backend/src/auth/`). Every sign-in method ends by calling
`session::start(user_id)`, which sets an HttpOnly session cookie, so the rest
of the app only ever sees a logged-in user.

- **Local** (`local.rs`): username + password, hashed with argon2id and a
  random per-user salt. Users created through SSO have no password unless an
  admin sets one.
- **OIDC** (`oidc.rs`): any OpenID Connect provider (PocketID, Authentik,
  Keycloak, Entra ID…), configured under **Settings → OIDC providers**.

### Setting up PocketID (or any OIDC provider)

1. Set `PUBLIC_URL` in `.env` to the address users reach OneTicket on, e.g.
   `https://tickets.example.com`, and restart.
2. In OneTicket, **Settings → OIDC providers → Add provider**. Enter a name,
   the issuer URL (PocketID: its base URL, e.g. `https://id.example.com`),
   and save. Copy the **callback URL** it shows.
3. In PocketID, create an OIDC client with that callback URL. Copy its
   client ID and secret back into OneTicket and save. **Test connection**
   checks the issuer.
4. Optional: in **Settings → Groups**, open a group and add an OIDC mapping,
   e.g. PocketID group `oneticket-admins` → Administrators.

Defaults: scopes `openid email profile groups`, groups claim `groups`. For
Keycloak-style roles use a dotted path such as `realm_access.roles`.

### How an OIDC sign-in works

1. The login button goes to `/api/auth/oidc/<slug>/login`. OneTicket reads
   the provider's `/.well-known/openid-configuration`, stores a single-use
   `state`, a `nonce` and a PKCE verifier, and redirects to the provider.
2. The provider sends the browser back to `/api/auth/oidc/<slug>/callback`
   with a code. OneTicket checks the `state` (single use, 10 minutes), then
   swaps the code for tokens server to server, using the client secret and
   PKCE verifier.
3. It verifies the ID token: signature against the provider's published
   keys (JWKS), issuer, audience (your client ID), expiry and nonce. Missing
   claims such as groups are filled from the userinfo endpoint.
4. It finds the OneTicket user, in this order:
   - a user already linked to this provider + subject (`sub`);
   - **adoption**: if allowed for the provider, the one existing user whose
     email matches, *only if the provider says `email_verified` is true*.
     The identity is then linked, so later sign-ins use `sub`, not email;
   - **auto-create**: if allowed, a new SSO-only user, named from
     `preferred_username` (or the email) with a number added if taken.
5. Group mappings for that provider are applied: the user is added to
   mapped groups they have at the provider and removed from ones they've
   lost. Memberships added by hand are never removed, and a sync never
   removes the last administrator.
6. A normal session starts and the user lands where they were going.

**Adoption trade-off:** anyone who controls an email at the provider gets
the OneTicket account with that email. That's why it requires
`email_verified`, and why it can be turned off per provider. With adoption
off, an SSO sign-in whose email already belongs to an account is refused
rather than creating a duplicate. Keep it on only for providers you control,
such as your own PocketID.

## Permissions

Admin rights come from groups. Members of any group marked **Members are
administrators** are admins; the built-in **Administrators** group always is
and can't be deleted. OneTicket refuses any change (removing a member,
disabling or deleting a user, deleting a provider) that would leave no active
administrator.

## Contacts

Contacts are the people a ticket is about: the **affected user / caller**.
They are not users. They can't sign in and have no groups; for now a contact
is just a name and an optional email (unique when set). Each ticket can have
one contact.

Anyone signed in can add and edit contacts on the **Contacts** page, or add
one straight from a ticket: search in the *Contact* field, and if nobody
matches choose *Create new contact* to add one in a pop-up (a smaller
*Not listed?* link does the same when there are matches). Only admins can delete a
contact, which clears it from any tickets that named it.

## Tickets

Every ticket has a **short description**, a **long description** and a
**contact** (in the API these are `title`, `description` and `contact_id`).

**Assignment emails.** When a ticket is created with an assignee (including
a new child or parent ticket), or an existing ticket is given a different
assignee, the assignee is emailed through the SMTP server in *Settings*.
The email says who assigned it and gives the status, contact, parent, the
description (rendered from markdown, with pasted images) and a link to the
ticket when `PUBLIC_URL` is set. Nothing is sent when you assign a ticket to
yourself, when the assignee has no email address or is deactivated, when
SMTP is off, or when they've turned it off in *Preferences*. The email is
sent in the background and never holds up or fails saving the ticket.

**Notes.** Add notes at the bottom of a ticket. Internal notes stay inside
OneTicket. A **public note** is also emailed to the ticket's contact, as
plain text and HTML, between the greeting and signature set in
*Settings › Public note email*. The note is always saved; the email is
sent in the background and the note shows whether it was *Emailed*,
*Email failed* (with the mail server's error) or *Not emailed* (no contact,
no email address, or SMTP turned off).

Notes and the long description are written in **markdown** (bold,
italics, lists, links, code, tables; single line breaks are kept) in a
single box that formats as you type, Obsidian-style: the markup (`**`,
`#`, a link's URL) shows only on the line you're editing. Task boxes can
be ticked in place, Ctrl+B / Ctrl+I toggle bold and italic, and
Ctrl/Cmd+click opens a link. Raw HTML is shown as text.
**Paste or drop an image** (PNG, JPEG, GIF or WebP, up to 10 MB) into a
note or the long description of an existing ticket to upload it to the
ticket and insert it at the cursor. Images are served only to signed-in users; a public note
email carries its images inline, so the contact sees them without signing
in. The plain-text part of the email is the note's markdown.

**Cascading.** A ticket has at most one parent and any number of children.
The *Child tickets* and *Parent tickets* tabs on a ticket list them, and
each tab can open a new ticket on that side. A new parent is inserted
between the ticket and its current parent, so nothing drops out of the
chain: `TICK00001 › TICK00002` plus a new parent of TICK00002 becomes
`TICK00001 › TICK00003 › TICK00002`.

**Resolve rules.** On a ticket's *Child tickets* tab, two tickboxes set how
it resolves with its children:

- *When this ticket is resolved, resolve its child tickets.* Open children
  are resolved too, and their children if they have the same rule.
- *When all child tickets are resolved or closed, resolve this ticket.* This
  can carry on upwards if the grandparent has the same rule.

Both are off by default. Turning one on applies it straight away, and
tickets that are already resolved or closed are left alone.

## Search

The search box in the top bar (**Ctrl+K**, or **/**) searches everything:
tickets, notes, contacts and users, plus groups, health checks and
settings pages for admins. It shows the top 5 matches as you type; **Enter**
or *Search for more* opens the search page, which has tabs per kind,
removable filter chips, an *Add filter* menu and paging. The query is in the
URL (`/search?q=...`), so a search can be bookmarked or shared.

Words match fuzzily: a typo or two, part of a word, or letters in order
(`tkdsc` finds "ticket description") still match, and better matches rank
higher. Every word has to match. `"quoted phrases"` must appear as written,
and `-word` leaves out anything containing it. A ticket number (`42`,
`TICK00042`) jumps straight to that ticket.

Filters are written inline, and typing a filter name and a colon offers its
values:

| Filter | Example | Matches |
|---|---|---|
| `type:` | `type:note` | ticket, note, contact, user, group, monitor, page |
| `status:` | `status:open,blocked` | ticket status (a comma means "or") |
| `is:` | `is:open`, `is:done`, `is:mine`, `is:unassigned`, `is:public` | open = not resolved/closed; public/internal for notes |
| `assigned:` | `assigned:blair`, `assigned:me`, `assigned:none` | the assignee, by username or (part of) their name or email |
| `by:` | `by:sam` | who opened the ticket or wrote the note |
| `contact:` | `contact:"Ann Lee"` | the ticket's contact, by name or email |
| `parent:` | `parent:TICK00012` | child tickets of a ticket |
| `after:` / `before:` | `after:2026-11-01`, `after:7d`, `before:today` | when it was created |

Put `-` in front of a filter to negate it (`-is:done`). Ticket filters also
apply to notes, through the note's ticket, and leave out the kinds they
can't apply to (a contact has no assignee). An unknown filter value is left
out with a warning, and an unknown filter name is searched as text.

## Settings

`/settings` in the UI:

- **My profile** (everyone): name, email, job title, department, phone, and change your own password.
- **Preferences** (everyone): theme (*Auto*, the default, follows your system's light/dark setting; or always *Light* / *Dark*), and whether to be emailed when a ticket is assigned to you (on by default). Preferences are saved to your account, so they follow you to any browser. The ticket list's status filter and *Top-level only* tickbox are remembered the same way.
- **Users** (admins): add users (with or without a password), edit profiles, manage their groups, disable or delete them, reset or remove passwords, and unlink SSO identities. Deleted users' tickets stay, with no creator or assignee.
- **Groups** (admins): create, rename and delete groups, manage members, mark a group as granting admin, and map OIDC groups to it.
- **OIDC providers** (admins): add and configure single sign-on providers.
- **Email (SMTP)** (admins): the outgoing mail server (host, port, STARTTLS / TLS / none, login, from address) and a *Send test email* button. Public notes are sent through it.
- **Public note email** (admins): the greeting (`{name}` is the contact's name) and signature around public notes.
- **Health checks** (admins): URLs OneTicket monitors. See below.

Secrets such as the SMTP password are encrypted with XChaCha20-Poly1305 before they're stored and are never returned by the API. The key is `SECRET_KEY`, or `secret.key` next to the database. **Back up `secret.key` with the database**: without it saved secrets can't be decrypted and have to be re-entered.

## Health checks

Admins paste one or more URLs (one per line) under **Settings → Health checks**. OneTicket requests each with a `GET` on its own schedule and shows its status (*pending*, *up*, *down* or *paused*), when it was last checked and what it got.

- **Check every** (default 60 s, at least 10 s) and **timeout** (default 10 s, at most 60 s and no longer than the interval).
- **Expected status**: the HTTP status that counts as up. Empty means any 2xx. Redirects are followed (up to 5) first, and TLS certificates are verified.
- **Failures before down** (default 3): a URL is only declared down after this many failed checks in a row, so one blip doesn't open a ticket.

When a URL goes down, a ticket *"{name} is down"* is opened with the error, in the name of the admin who added the check. The first good check after that resolves it (applying the usual resolve rules) and adds an internal note from *Health check*. A check never has more than one open ticket: if someone resolves or closes it while the URL is still down, no new one is opened until the URL has come back and gone down again. Pausing or deleting a check leaves its ticket as it is. *Check now* runs a check straight away; it counts like a scheduled one.

### Webhooks (Pangolin and others)

A **webhook** check lets another system tell OneTicket when a service goes
down or comes back, instead of OneTicket polling it. Add one under
**Settings → Health checks → Webhooks** and give the caller its secret URL,
`https://<PUBLIC_URL>/api/webhooks/<token>`. Anyone with the URL can open
and resolve tickets for it, so keep it secret; *New URL* replaces it.

The caller can't know ticket numbers, so OneTicket tracks each **service**
the webhook reports on by name. When a service is reported down, a ticket
*"{service} is {status}"* (e.g. *"Plex is unhealthy"*) is opened in the
name of the admin who added the webhook, unless that service already has
one open. When it's reported up again, the ticket is resolved with an
internal note. A status change while it's down (*degraded* → *unhealthy*)
is noted on the ticket; repeats are not. As with URL checks, if someone
resolves or closes the ticket while the service is still down, no new
ticket is opened until it has come back and gone down again. The last 50
calls per webhook are listed with what OneTicket did, and with the body
that was sent.

**Pangolin:** in Pangolin, open **Alerting → Create Rule**. Choose the
source (resources, sites or health checks) and the *… status changes*
trigger, so one rule reports both down and up. Add a **Webhook** action
with method POST and the OneTicket URL, and leave the body template off.
Pangolin's *send test alert* shows up in the webhook's recent calls without
opening a ticket. Pangolin refuses `localhost` URLs, and from inside its
container the public name may not lead anywhere reachable. Any address
that reaches OneTicket works, since only the `/api/webhooks/<token>` part
matters: for example the Docker gateway (`http://172.x.0.1:8470/...`) or
`http://oneticket:8470/...` on a shared Docker network. Services are named by kind and name in Pangolin
(`resource:plex`), so renaming one there starts a new service here.

**Other tools** can send any of these:

- JSON: `{"service": "VPN", "status": "down", "message": "no route"}`
- Query parameters on a GET or POST: `?service=VPN&status=up`
- An Uptime Kuma webhook.

Statuses like *down*, *offline*, *unhealthy*, *degraded*, *critical* and
*firing* count as down. *up*, *online*, *healthy*, *ok* and *resolved* count
as up. Anything else is logged and ignored. `?service=` overrides a body in
another format.

## API

| Method | Path | Notes |
| --- | --- | --- |
| GET | `/api/health` | Liveness |
| GET | `/api/auth/providers` | Available login methods |
| POST | `/api/auth/local/login` | `{username, password}` |
| POST | `/api/auth/logout` | |
| GET | `/api/auth/me` | Current user |
| GET / PATCH | `/api/preferences` | Your own preferences as `{key: value}` (any JSON values) / merge `{key: value}`, where `null` removes a key. Keys: up to 64 of `A-Z a-z 0-9 . _ -` |
| GET / POST | `/api/users` | List users / create user (admin) |
| GET / PATCH | `/api/users/{id}` | User with groups / update profile (self or admin); `is_admin`, `is_active` admin only |
| PUT | `/api/users/{id}/password` | `{new_password, current_password?}`; current password required for your own, admins can reset anyone's |
| GET / POST | `/api/groups` | List groups / create (admin) |
| GET / PATCH / DELETE | `/api/groups/{id}` | Group with members / rename / delete (admin) |
| PUT / DELETE | `/api/groups/{id}/members/{user_id}` | Add / remove member (admin) |
| GET / PUT | `/api/smtp` | SMTP settings (admin). `password` is write-only; empty keeps it, `clear_password: true` removes it |
| POST | `/api/smtp/test` | `{to?}` sends a test email with the saved settings (admin); defaults to your own email |
| GET | `/api/search?q=&limit=&offset=` | Fuzzy search over everything, with inline filters (see *Search*). Returns `{hits: [{kind, id, title, subtitle, snippet, status, url, score}], total, counts, filters, warnings}`; `limit` defaults to 20, at most 100 |
| GET / POST | `/api/contacts?q=` | List contacts (`q` searches name and email) / create `{name, email?}` |
| GET / PUT / DELETE | `/api/contacts/{id}` | Contact / update `{name, email?}` / delete (admin) |
| GET | `/api/tickets?status=&parent=` | `parent=none` for top-level, or a ticket ID for its children |
| POST | `/api/tickets` | `{title, description?, parent_id?, assignee_id?, contact_id?}`. Responses include `contact: {id, name, email}` or null |
| GET | `/api/tickets/TICK00001` | Ticket plus `ancestors` and `children` |
| PATCH | `/api/tickets/TICK00001` | Any of `title`, `description`, `status`, `assignee_id` (null unassigns), `contact_id` (null clears), `resolve_children`, `resolve_when_children_done` |
| POST | `/api/tickets/TICK00001/parent` | `{title, description?, assignee_id?, contact_id?}` creates a ticket and makes it this ticket's parent, inserted below any existing parent |
| GET / POST | `/api/tickets/TICK00001/notes` | List notes / add `{body, is_public?}` (`body` is markdown). Public notes include `email_status` (`pending`, `sent`, `failed`, `skipped`), `email_to` and `email_error` |
| POST | `/api/tickets/TICK00001/images` | Raw image as the body (PNG, JPEG, GIF or WebP, up to 10 MB; type is read from the file). Returns `{url}` to put in a note as `![image](url)` |
| GET | `/api/images/{token}` | An uploaded note image |
| GET / PUT | `/api/note-email` | `{greeting, signature}` for public note emails (admin) |
| GET / POST | `/api/monitors` | List health checks / add `{urls: [...], interval_secs?, timeout_secs?, expected_status?, failure_threshold?}`, one check per URL (admin) |
| GET / POST | `/api/webhook-checks` | List webhooks with their services and recent calls / add `{name}` (admin). Each has a `url` |
| PATCH / DELETE | `/api/webhook-checks/{id}` | Any of `name`, `enabled`, `new_token: true` (replaces the URL) / delete (admin) |
| DELETE | `/api/webhook-checks/{id}/services/{service_id}` | Forget a service; its ticket stays as it is (admin) |
| GET / POST | `/api/webhooks/{token}` | Called by Pangolin, Uptime Kuma or anything else, no session: the token is the secret. Returns `{service, state, outcome, ticket}`; 400 if the call can't be read, 404 for an unknown token |
| PATCH / DELETE | `/api/monitors/{id}` | Any of `name`, `url`, `enabled`, `interval_secs`, `timeout_secs`, `expected_status` (null for any 2xx), `failure_threshold` / delete (admin) |
| POST | `/api/monitors/{id}/check` | Check now and return the result (admin) |

Statuses: `open`, `in_progress`, `blocked`, `resolved`, `closed`.

## Development

```sh
# backend (needs Rust)
cd backend && COOKIE_SECURE=false DB_PATH=./dev.db STATIC_DIR=../frontend/dist \
  ADMIN_USERNAME=admin ADMIN_PASSWORD=change-me-please cargo run
# frontend with hot reload, proxies /api to :8470
cd frontend && npm install && npm run dev
```
