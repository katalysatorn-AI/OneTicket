# API reference

All endpoints are under `/api` and return JSON. Errors look like `{"error": "..."}`. Apart from `/api/health`, the login endpoints and `/api/webhooks/{token}`, every endpoint needs a session cookie (sign in with `/api/auth/local/login` or an OIDC provider) or an [API token](../01-user-guide/08-authentication.md#api-tokens) (`Authorization: Bearer ot_…`). Endpoints marked *admin* need an administrator.

Ticket IDs in paths use the `TICK00001` form. Statuses: `open`, `in_progress`, `blocked`, `resolved`, `closed`. `closed` can't be set through the API (400): a resolved ticket closes by itself after `close_after_days`. Any change to a closed ticket, its notes, images, or parent and child links returns **409** `TICK00001 is closed and can't be changed`.

Tickets include `resolved_at` and `closed_at` (null unless in that status), `closes_at` (for a resolved ticket, when it will close), and `updated_by`: who last changed it or added a note (a username, or what acted on its own, e.g. `Health check`), with `updated_at`.

## Conventions

- **Auth:** a session cookie from `/api/auth/local/login` or an OIDC sign-in. Without one: `401`. Admin-only endpoints answer `403` to other users.
- **Errors** are always JSON, `{"error": "..."}`:

  | Status | When |
  |---|---|
  | `400` | Invalid input: a body that isn't JSON or has the wrong fields, a bad query parameter, a value out of range |
  | `401` / `403` | Not signed in / not allowed |
  | `404` | No such thing, or an unknown `/api` path |
  | `405` | Method not allowed for the path (`Allow` lists the ones that are) |
  | `409` | Conflict, e.g. a name already used, or a change that would leave no administrator |
  | `415` | A body without `Content-Type: application/json` |
  | `429` | Too many failed sign-ins (`Retry-After` says when to try again) |
  | `500` | Internal error; the details are in the server log only |

- **PATCH vs PUT:** `PATCH` changes only the fields you send. `PUT` replaces the whole thing: settings, contacts, CIs and CI kinds.
- **IDs:** tickets (`TICK00001`) and Configuration Items (`CI00001`) have string IDs. Everything else has numbers.
- **Times** are UTC, ISO 8601 (`2026-12-05T09:32:52Z`).
- **Lists:** ticket lists are paged (see [Paging](#paging)). Other lists are plain arrays.
- **Users as others see them:** non-admins get the directory fields of other users (`id, username, display_name, email, job_title, department, phone, is_admin, is_active`, plus `groups`). Sign-in details (`has_password`, `managed_by`, `managed_name`, `managed_email`, `email_self_set`, `identities`) and groups' `oidc_mappings` are for admins. Your own `/api/auth/me` has everything.
- **Secrets are write-only:** the SMTP password and OIDC client secrets are never returned.

| Method | Path | Notes |
| --- | --- | --- |
| GET | `/api/health` | Liveness |
| GET | `/api/auth/providers` | Available login methods |
| POST | `/api/auth/local/login` | `{username, password}` |
| POST | `/api/auth/logout` | |
| GET | `/api/auth/me` | Current user |
| GET | `/api/auth/oidc/{slug}/login` | Starts an OIDC sign-in (browser redirect) |
| GET | `/api/auth/oidc/{slug}/callback` | OIDC redirect target; give this URL to the provider |
| GET / PATCH | `/api/preferences` | Your own preferences as `{key: value}` (any JSON values) / merge `{key: value}`, where `null` removes a key. Keys: up to 64 of `A-Z a-z 0-9 . _ -`. The app uses e.g. `theme`, `accent`, `ticketList.filters`, `email.assigned` and `home.queue` (a queue ID, or null for all tickets) |
| GET / POST | `/api/users` | List users / create user (admin) |
| GET / PATCH / DELETE | `/api/users/{id}` | User with groups / update profile (self or admin); `is_active` and `confirm_email: true` admin only / delete (admin). Users include `managed_by` (provider name), `managed_name`, `managed_email` and `email_self_set`. Changing a managed field is refused (400) for everyone. Changing `email` is admin-only unless the account setting allows it; then it marks the email self-set. Duplicate emails give 409 |
| GET / PUT | `/api/account-settings` | `{users_can_change_email}`; any signed-in user can read, admins update |
| PUT | `/api/users/{id}/password` | `{new_password, current_password?}`; current password required for your own, admins can reset anyone's. DELETE removes the password (admin) |
| DELETE | `/api/users/{id}/identities/{identity_id}` | Unlink an SSO identity (admin) |
| GET / POST | `/api/groups` | List groups / create (admin): `{name, description?, grants_admin?, is_assignment?, auto_assign?}`. `auto_assign` is `off` (default), `round_robin` or `least_busy` |
| GET / PATCH / DELETE | `/api/groups/{id}` | Group with members / change `name`, `description`, `grants_admin`, `is_assignment`, `auto_assign` / delete (admin) |
| PUT / DELETE | `/api/groups/{id}/members/{user_id}` | Add / remove member (admin) |
| POST | `/api/groups/{id}/oidc-mappings` | `{provider_id, oidc_group}` maps a provider group to this group (admin) |
| DELETE | `/api/groups/{id}/oidc-mappings/{mapping_id}` | Remove a mapping (admin) |
| GET / POST | `/api/oidc-providers` | List / add OIDC providers (admin): `{name, issuer_url, client_id, client_secret?, slug?, scopes?, groups_claim?, allow_email_adoption?, auto_create_users?, enabled?}` |
| GET / PATCH / DELETE | `/api/oidc-providers/{id}` | Provider / update (same fields; `client_secret` is write-only, empty keeps it, `clear_client_secret: true` removes it) / delete (admin) |
| POST | `/api/oidc-providers/{id}/test` | Check the issuer's discovery document (admin) |
| GET / PUT | `/api/smtp` | SMTP settings (admin). `password` is write-only; empty keeps it, `clear_password: true` removes it |
| POST | `/api/smtp/test` | `{to?}` sends a test email with the saved settings (admin); defaults to your own email |
| GET | `/api/search?q=&limit=&offset=` | Fuzzy search over everything, with inline filters (see *Search*). Returns `{hits: [{kind, id, title, subtitle, snippet, status, url, score}], total, counts, filters, warnings}`; `limit` defaults to 20, at most 100 |
| GET / POST | `/api/cis?q=&kind_id=&status=&owner_group_id=&parent=` | List CIs (`q`: name, or an exact `CI00001`; `parent`: a CI ID or `none`) / create `{name, kind_id?, status?, parent_id?, owner_group_id?, contact_id?, description?, attributes?: [{key, value}]}`. Needs admin or membership of the owner group. Each CI has `can_edit` |
| GET / PUT / DELETE | `/api/cis/{id}` | CI with `ancestors`, `children`, `attributes`, `notes`, `tickets` and `checks` / replace (owner group or admin; 409 if retired; retiring is refused while open tickets are about it) / delete (admin; children move up) |
| POST | `/api/cis/{id}/notes` | Add `{body}` to the CI's log (anyone; 409 if retired). Never emailed |
| POST | `/api/cis/{id}/reactivate` | Undo a retirement (admin) |
| GET | `/api/cis/{id}/history` | Every change to the CI, newest first, shaped like the ticket history. `field`: `created`, `name`, `description`, `status`, `kind`, `owner_group`, `contact`, `parent`, `child`, `attribute`, `attribute_moved`, `ticket`, `monitor`, `service`, `note`. Attributes are `"key: value"`; `attribute_moved` has the key in `old_value` and its new place (1 = first) in `new_value` |
| GET / POST | `/api/ci-kinds` | List kinds with `ci_count` / add `{name}` (admin) |
| PUT / DELETE | `/api/ci-kinds/{id}` | Rename `{name}` / delete (admin; 409 while in use) |
| GET / POST | `/api/contacts?q=` | List contacts (`q` searches name and email) / create `{name, email?}` |
| GET / PUT / DELETE | `/api/contacts/{id}` | Contact / update `{name, email?}` / delete (admin) |
| GET | `/api/tickets` | One page of tickets: `{tickets, total, limit, offset, sort, warnings}`. See [Paging](#paging). Filters: `status` and `priority` (comma lists, e.g. `status=open,blocked&priority=1,2`), `parent` (`none` for top-level, or a ticket ID for its children), `q` ([search syntax](../01-user-guide/07-search.md), e.g. `group:"Service Desk" assigned:me Berlin`; problems with it come back in `warnings`) |
| POST | `/api/tickets` | `{title, impact?, degradation?, priority?, description?, parent_id?, assignment_group_id?, assignee_id?, contact_ids?, ci_ids?}`. `ci_ids` are CI IDs (`"CI00003"`); retired CIs give 400. Responses include `contacts: [{id, name, email}]` and `cis: [{id, name, status}]` (in order), `assignment_group_id` and `assignment_group` (name). The group must be an assignment group and the assignee an active user who is a member of it; otherwise 400. Leaving `assignment_group_id` out (with no `assignee_id`) gives the ticket the default assignment group, if one is set; `null` means no group. Repeated contact ids are dropped; unknown ones give 400 |
| GET | `/api/tickets/TICK00001` | Ticket plus `ancestors` and `children` |
| PATCH | `/api/tickets/TICK00001` | Any of `impact` (`one`, `team`, `site`, `everyone`), `degradation` (`minor`, `degraded`, `partial`, `down`), `priority` (1–4; send it only to change it: a new impact or degradation otherwise resets it from the matrix; refused in automatic mode unless it equals the matrix's), `title`, `description`, `status` (not `closed`), `assignment_group_id` (null removes; a new group unassigns an assignee who isn't a member, unless `assignee_id` is in the same request), `assignee_id` (null unassigns), `contact_ids` (replaces the list; `[]` removes all), `ci_ids` (replaces the list; a retired CI already on the ticket may stay, others give 400), `resolve_children`, `resolve_when_children_done`. `due_at`: a due date set by hand (RFC 3339), or `null` to use the SLA target. Tickets also carry `respond_by`, `responded_at`, `due_at`, `due_by_hand`, `sla` (`on_track`, `due_soon`, `overdue`, `met`, `missed`) and `response_sla` (`pending`, `overdue`, `met`, `missed`) |
| POST | `/api/tickets/TICK00001/parent` | `{title, description?, assignment_group_id?, assignee_id?, contact_ids?}` creates a ticket and makes it this ticket's parent, inserted below any existing parent. `assignment_group_id` works as for `POST /api/tickets` (left out: the default group) |
| GET | `/api/tickets/TICK00001/history` | Every change to the ticket, newest first: `[{id, field, old_value, new_value, actor, via, created_at}]`. `field`: `created`, `title`, `description`, `status`, `group`, `assignee`, `parent`, `resolve_children`, `resolve_when_children_done`, `contact`, `ci`, `contact_moved`, `ci_moved`, `child`, `note`, `email_sent`, `email_failed`. Values are as shown at the time (names, `TICK…`/`CI…` ids); `null` means none (added: no `old_value`; removed: no `new_value`). `actor`: the user, `null` for OneTicket or a deleted user; `via`: how (e.g. `Webhook "Pangolin"`, `Resolve rules`) |
| GET / POST | `/api/tickets/TICK00001/notes` | List notes / add `{body, is_public?, attachment_ids?}` (`body` is markdown; `attachment_ids`: files you uploaded to the ticket without a note, which move onto it and go with its email; any other id is 400). Public notes include `email_status` (`pending`, `sent`, `failed`, `skipped`), `email_to` (comma-separated addresses) and `email_error` (also set on a sent note when some contacts were left out) |
| PUT | `/api/branding/history-colours` | Admin: `{public, internal, change}`, each `#rrggbb` (or `#rgb`) or null for the default. Returns the branding. `GET /api/branding` includes them as `history_colours` |
| GET / PUT | `/api/branding` | `{title, saved_title, default_title, locked, logo}`; GET needs no session. PUT `{title}` (admin; empty or null for the default; 409 when `ONETICKET_TITLE` is set). `logo` is the logo's URL or null |
| GET / PUT / DELETE | `/api/branding/logo` | The logo image (no session; cached, its URL changes with each upload) / upload it as the raw body: PNG, JPEG, GIF or WebP, up to 1 MB (admin) / remove it (admin) |
| GET | `/api/encryption` | `{encrypted, can_encrypt, prompt, key_source}`. `prompt`: ask this user (an admin) to encrypt. `key_source`: `DATA_KEY` or `data.key` |
| POST | `/api/encryption` | Admin: encrypt now. Answers 202, then OneTicket restarts and encrypts the database. 409 if already encrypted or `ENCRYPT_DATA=false` |
| PUT | `/api/encryption/prompt` | Admin: `{prompt: "never" \| "ask"}` (Don't ask again) |
| GET / POST | `/api/portal-forms` | Admin: [service portal](../01-user-guide/04-service-portal.md) forms / create one: `{name, description, category, title_template, description_template, note_template, assignment_group_id, impact, degradation, enabled, position, group_ids, ci_ids, variables: [{key, label, kind, required, options, help}]}`. `kind`: `text`, `textarea`, `choice`, `date`, `user`, `ci`. Responses add `id`, `groups`, `cis` (`[id, name]` pairs) and `ticket_count` |
| GET / PUT / DELETE | `/api/portal-forms/{id}` | Admin: one form. Deleting keeps its tickets |
| GET | `/api/portal-forms/info` | `{url, port}` (any staff user): `PORTAL_PUBLIC_URL` and the portal's port (null if off) |
| GET / PUT | `/api/sla` | `{warn_percent, targets: [{priority, response_minutes, resolve_minutes}]}`; a null target means none. PUT is admin-only and moves the dates of tickets that aren't done, except due dates set by hand |
| GET / PUT | `/api/priority` | `{mode, matrix: [{impact, degradation, priority}]}`. `mode`: `suggested` or `automatic`. PUT is admin; in automatic mode it sets every ticket that isn't closed to the matrix's priority |
| GET / PUT | `/api/ticket-settings` | `{close_after_days, default_assignment_group_id, attachment_max_mb, survey_enabled}`: days after being resolved that a ticket closes by itself (1–365, default 7), and the group new tickets get when none is chosen (`null`: none; must be an assignment group). GET for anyone signed in, PUT admin. PUT takes any field on its own; a new `close_after_days` closes tickets already due straight away. `survey_enabled: true` turns on [satisfaction surveys](../01-user-guide/02-tickets.md#satisfaction-surveys) for tickets resolved from then on, and is refused without SMTP and `PORTAL_PUBLIC_URL` |
| POST | `/api/tickets/TICK00001/images` | Raw image as the body (PNG, JPEG, GIF or WebP, up to 10 MB; type is read from the file). Returns `{url}` to put in a note as `![image](url)` |
| GET | `/api/images/{token}` | An uploaded note image |
| GET / PUT | `/api/note-email` | `{greeting, signature}` for public note emails (admin) |
| GET / POST | `/api/monitors` | List health checks / add `{urls: [...], interval_secs?, timeout_secs?, expected_status?, failure_threshold?}`, one check per URL (admin). Each check / service includes `ci_maintenance`: its CI is in maintenance, so outages are logged on the CI and open no tickets |
| GET / POST | `/api/webhook-checks` | List webhooks with their services and recent calls / add `{name}` (admin). Each has a `url`. Each check / service includes `ci_maintenance`: its CI is in maintenance, so outages are logged on the CI and open no tickets |
| PATCH / DELETE | `/api/webhook-checks/{id}` | Any of `name`, `enabled`, `new_token: true` (replaces the URL) / delete (admin) |
| DELETE | `/api/webhook-checks/{id}/services/{service_id}` | Forget a service; its ticket stays as it is (admin) |
| PATCH | `/api/webhook-checks/{id}/services/{service_id}` | Link the service to a CI `{ci_id: "CI00003"}`, never link `{ci_id: null}`, or match by name again `{match_by_name: true}` (admin). Services carry `ci`, `ci_name` and `ci_source` (`name`, `manual` or null) |
| GET / POST | `/api/queues` | Queues you own or that are shared with you / create one: `{name, query, user_ids?, group_ids?}`. Each queue has `id`, `name`, `query`, `owner_id`, `owner`, `can_edit`, `shared_users` and `shared_groups` (`[{id, name}]`), `count` (tickets matching now) and `warnings` (e.g. a name that matches nobody) |
| GET / PATCH / DELETE | `/api/queues/{id}` | One queue / change `name`, `query`, `user_ids`, `group_ids` (each list replaces the shares) / delete. Owner or admin only, otherwise 403; a queue you can't see gives 404 |
| GET | `/api/queues/{id}/tickets` | One page of the queue's tickets for you, same shape as `GET /api/tickets`. Default sort `-updated` (most recently updated first). See [Paging](#paging) |
| GET | `/api/queues/preview?q=` | One page of the tickets a query matches, without saving it; `total` is how many |
| GET / POST | `/api/presence/TICK00001` | Who else is on the ticket: `[{user_id, name, activity, field}]`, one entry per person, never yourself / report this tab: `{tab, activity: "viewing" \| "writing" \| "gone", field?: "description" \| "note"}` (`tab` is any id unique to the page). Pages report every 15 s; a tab that stops is dropped after 40 s. Returns 204 |
| GET | `/api/notifications?unread=&limit=` | Your notifications, newest first (default 30, at most 200; `unread=true` for unread only): `{unread, notifications: [{id, ticket, ticket_title, kind, actor, detail, created_at, read}]}`. `kind` is `assigned`, `assigned_group` (`detail`: the group), `note` (`detail`: its first line) `status` (`detail`: the new status) or `mention` (`detail`: the note's first line) |
| POST | `/api/notifications/read` | Mark your notifications read: `{ids: [...]}`, `{ticket: "TICK00001"}` or `{all: true}`. Returns `{unread}` |
| GET / POST | `/api/tickets/{id}/ci-task` | For a *Create a CI* task ticket: the webhook service it is about `{webhook_id, webhook, service_id, service, state, ci, ci_name, ci_source, outage_ticket}`, or null / settle it with `{ci_id: "CI00003"}` (links the service, adds the CI to its open outage ticket and resolves the task) or `{ci_id: null}` for no CI (admin) |
| GET | `/api/tokens?all=` | Your API tokens (admins: `all=true` for every token): `[{id, name, prefix, user_id, user, service, created_by, created_at, expires_at, last_used_at, revoked_at, revoked_by, active}]` |
| POST | `/api/tokens` | Make a token: `{name, expires_in_days (1–730), service_account_id?}` (a service account's token: admin). Returns the token once, as `token`. Needs *can create tokens*; never with a token (403) |
| DELETE | `/api/tokens/{id}` | Revoke a token (its owner, or admin) |
| GET / POST | `/api/service-accounts` | List or add service accounts: `{username, display_name?}` (admin; not with a token) |
| GET | `/api/tickets/{id}/attachments` | The ticket's files: `[{id, note_id, filename, content_type, size, uploaded_by, uploaded_by_id, created_at}]` |
| POST | `/api/tickets/{id}/attachments?name=&note_id=` | Upload one file, the raw file as the body (at most `attachment_max_mb`, from `/api/ticket-settings`) |
| GET | `/api/attachments/{id}` | Download a file (always as an attachment) |
| DELETE | `/api/attachments/{id}` | Remove a file (its uploader, or admin; not on a closed ticket) |
| GET | `/api/tickets/{id}/watchers` | Who watches the ticket: `[{id, username, name}]` |
| PUT / DELETE | `/api/tickets/{id}/watch` | Watch or stop watching the ticket; returns the new watcher list |
| GET / POST | `/api/canned-responses` | Shared responses and your own: `[{id, name, body, shared, ...}]`; add one with `{name, body, shared}` (`shared: true`: admin) |
| PUT / DELETE | `/api/canned-responses/{id}` | Change or delete a response. Someone else's personal response is 404; a shared one is 403 for non-admins |
| GET / POST | `/api/recurring-tickets` | [Recurring tickets](../01-user-guide/02-tickets.md#recurring-tickets) (admin). Body: `{title, description?, impact?, degradation?, assignment_group_id?, contact_ids?, ci_ids?, enabled?, schedule: {unit ('day', 'week' or 'month'), every?, weekdays? (1–7, Monday first), month_day? (1–31), start_on (YYYY-MM-DD), at_time (HH:MM), timezone}}`. Returned with `contacts`, `cis`, `upcoming` (the next three times, UTC), `last_at`, `last_ticket` and `last_error` |
| PUT / DELETE | `/api/recurring-tickets/{id}` | Replace or delete one (admin). Its tickets stay |
| POST | `/api/recurring-tickets/{id}/run` | Open a ticket from it now, as you (admin): `{id}`. The schedule doesn't change |
| GET | `/api/reports?from=YYYY-MM-DD&to=YYYY-MM-DD` | The reports for a period (both dates included; default the last 30 days). `satisfaction: {sent, answered, average, counts: [n1..n5], comments: [{ticket, title, rating, comment, answered_at}]}` |
| GET | `/api/reports/tickets.csv?from=&to=` | The period's tickets as CSV |
| POST | `/api/tickets/bulk` | `{ids: [...], changes: {status?, priority?, assignment_group_id?, assignee_id?}}`: the same change to up to 500 tickets, each like a PATCH. Returns `[{id, error}]` per ticket; other fields are refused |
| GET | `/api/tickets/{id}/satisfaction` | The ticket's [satisfaction survey](../01-user-guide/02-tickets.md#satisfaction-surveys): `{contact, sent_at, expires_at, rating, comment, answered_at}`, or `null` if none was sent |
| POST | `/api/tickets/{id}/contact-access` | `{contact_id}`: email that contact a single-use [access link](../01-user-guide/03-contacts.md#access-links). Returns `{to, expires_at}` |
| GET / PUT | `/api/mail-in` | [Email in](../01-user-guide/02-tickets.md#email-in) settings (admin): `{enabled, host, port, tls_mode ('tls' or 'none'), username, has_password, folder, interval_minutes, group_id, create_contacts, last_check_at, last_check_error, recent: [{from_address, subject, outcome, ticket, detail, received_at}]}`. PUT takes the same with `password?` / `clear_password?` |
| POST | `/api/mail-in/check` | Check the mailbox now with the saved settings (admin): `{handled, error}` |
| GET / POST | `/api/outgoing-webhooks` | [Outgoing webhooks](../01-user-guide/10-health-checks.md#outgoing-webhooks) (admin): `[{id, name, enabled, format, url_hint, has_secret, events, group_id, max_priority, last_sent_at, last_status, last_error}]`; add with `{name, enabled, format (slack, discord, ntfy, json), url, secret?, events: [created, assigned, status, sla_warning, sla_breached], group_id?, max_priority?}` |
| PUT / DELETE | `/api/outgoing-webhooks/{id}` | Change (empty `url` / `secret` keep the stored ones; `clear_secret`) or delete (admin) |
| POST | `/api/outgoing-webhooks/{id}/test` | Post a made-up event once: `{ok, status, error}` (admin) |
| GET / POST | `/api/kb?q=&status=&limit=` | [Knowledge base](../01-user-guide/05-knowledge-base.md) search, best matches first: `[{id, title, folder, status, audience, excerpt, updated_at}]` (`KB00001` finds that article). POST adds one: `{title, body, folder_id?, status ('draft' or 'published'), audience ('public' or 'internal')}` |
| GET | `/api/kb/tree` | Every folder and article title for the sidebar: `{folders: [{id, name, parent_id, position}], articles: [{id, title, folder_id, status, audience}]}` |
| GET / PUT / DELETE | `/api/kb/{id}` | One article: `{id, title, body, folder_id, folder (its path), status, audience, created_by, created_by_id, updated_by, created_at, updated_at}`. PUT takes the same as POST; DELETE is for its author or an admin |
| POST | `/api/kb-folders` | `{name, parent_id?}`: add a folder |
| PUT / DELETE | `/api/kb-folders/{id}` | Rename or move (`{name, parent_id?}`; not into itself), or delete an empty folder (`409` otherwise) |
| GET | `/api/events` | Server-sent event stream. It sends a `tickets` event (data `changed`) whenever tickets may have changed: after any successful write through the API (except auth, preferences and presence), webhook calls that change a service, and health checks that change state. It sends a `presence` event (data: the ticket ID) when who is viewing or writing on a ticket changes. Clients reload through the normal endpoints; the event carries nothing else. A keep-alive comment is sent every 20 s A `notifications` event (data `changed`) goes only to the tabs of the user whose notifications changed. |
| GET / POST | `/api/webhooks/{token}` | Called by Pangolin, Uptime Kuma or anything else, no session: the token is the secret. Returns `{service, state, outcome, ticket}`; 400 if the call can't be read, 404 for an unknown token |
| PATCH / DELETE | `/api/monitors/{id}` | Any of `name`, `url`, `enabled`, `interval_secs`, `timeout_secs`, `expected_status` (null for any 2xx), `failure_threshold`, `ci_id` (a CI ID, or null) / delete (admin) |
| POST | `/api/monitors/{id}/check` | Check now and return the result (admin) |

OIDC sign-in uses `/api/auth/oidc/<slug>/login` and `/api/auth/oidc/<slug>/callback`; see [Authentication and SSO](../01-user-guide/08-authentication.md#how-an-oidc-sign-in-works).

## Paging

Lists of tickets (`GET /api/tickets`, `GET /api/queues/{id}/tickets`, `GET /api/queues/preview`) return one page at a time:

| Parameter | Default | |
|---|---|---|
| `limit` | `50` | Tickets per page, 1 to 500 |
| `offset` | `0` | How many tickets to skip |
| `sort` | `-id` (queues: `-updated`) | `id`, `updated`, `priority`, `status` (open → closed), `title` or `due` (tickets without a due date, or done, last either way). A leading `-` sorts descending. Ties go by ticket ID |

The response is `{tickets, total, limit, offset, sort, warnings}`. `total` counts the matching tickets on all pages. An offset past the end gives an empty `tickets` with the right `total`. Invalid values are refused with `400`.

Before 0.20.0, `GET /api/tickets` returned a plain array of every ticket, and the queue endpoints returned `{tickets, warnings}` with all of them.

## Service portal API

Only on the portal's port (`PORTAL_PORT`), with the portal's own session cookie (`oneticket_portal_session`). Sign in there with `POST /api/auth/local/login` or `/api/auth/oidc/<slug>/login`; `/api/auth/me`, `/api/auth/logout`, `/api/auth/providers` and `GET /api/branding` work as on the app. No other staff endpoint exists on the portal's port.

| Method | Path | Notes |
|---|---|---|
| GET | `/api/portal/forms` | Forms you may use: `[{id, name, description, category, variables}]` |
| POST | `/api/portal/tickets` | Raise a ticket. From a form: `{form_id, values: {key: value}}` (person: a user id, CI: `CI00001`, date: `YYYY-MM-DD`). General request: `{title, description, impact, degradation}`. Returns `{id}` |
| GET | `/api/portal/tickets?show=open\|done\|all` | Your tickets (raised by you or naming your contact), newest update first, 500 at most: `[{id, title, status, form, created_at, updated_at}]` |
| GET | `/api/portal/tickets/{id}` | One of your tickets with its public notes: `{id, title, description, status, form, created_at, updated_at, resolved_at, due_at, notes: [{author, body, created_at, mine}]}`. Anyone else's is `404`; each note has `id` and `files: [{id, filename, size}]` |
| POST | `/api/portal/tickets/{id}/notes` | `{body, attachment_ids?}`: reply as a public note (not emailed), with files uploaded for it. Returns the ticket |
| POST | `/api/portal/tickets/{id}/files?name=` | Upload a file for a reply, the raw file as the body: `{id, filename, size}` |
| GET | `/api/portal/tickets/{id}/files/{file}` | Download a file on one of the ticket's public notes |
| GET | `/api/portal/kb?q=&limit=` | Published articles for everyone: `[{id, title, folder, excerpt, updated_at, ...}]` |
| GET | `/api/portal/kb/tree` | Those articles and the folders that lead to them, as `/api/kb/tree` |
| GET | `/api/portal/kb/{id}` | `{id, title, body, folder, updated_at}`; drafts and staff-only articles are `404` |
| GET | `/api/portal/users?q=` / `/api/portal/cis?q=` | `[{id, name}]`, 20 at most, for person and CI variables |

Contacts with an [access link](../01-user-guide/03-contacts.md#access-links) use their own endpoints, with the `oneticket_contact` cookie:

| Method | Path | Notes |
|---|---|---|
| POST | `/api/portal/contact/redeem` | `{token}`: redeem a link once for a one-day session |
| GET | `/api/portal/contact/ticket` | The ticket with its public notes; each note has `files: [{id, filename, size}]` |
| GET | `/api/portal/contact/files/{file}` | Download a file on one of the ticket's public notes |
| POST | `/api/portal/contact/notes` | `{body}`: reply as a public note (not emailed) |
| POST | `/api/portal/contact/logout` | End the session |

[Satisfaction surveys](../01-user-guide/02-tickets.md#satisfaction-surveys) need no session: the emailed token is the key, and reaches only that survey.

| Method | Path | Notes |
|---|---|---|
| GET | `/api/portal/survey/{token}` | `{ticket, title, rating, comment, expires_at}`; an unknown or expired token is `404` |
| PUT | `/api/portal/survey/{token}` | `{rating (1–5), comment?}`: save or change the answer until the link expires. Returns the survey |
