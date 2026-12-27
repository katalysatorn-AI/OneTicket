# Users, groups and settings

## Permissions

Admin rights come from groups. Members of any group marked **Members are administrators** are admins; the built-in **Administrators** group always is and can't be deleted.

OneTicket refuses any change that would leave no active administrator: removing a member, disabling or deleting a user, or deleting a provider.

Groups can also grant **Members can create API tokens** (see [API tokens](08-authentication.md#api-tokens)); admins always can. Users have `is_service` (service accounts) and `can_create_tokens`.

## Settings pages

Everything is under `/settings` in the UI. *My profile* and *Preferences* come first; the admin-only pages follow under an **Administration** heading, which non-admins don't see.

| Page | Who | What |
|---|---|---|
| **My profile** | everyone | Name, email, job title, department, phone, and change your own password. Email can only be changed by an admin unless *Let users change their own email* is on. Name and email managed by an identity provider are read-only ([authentication](08-authentication.md#fields-managed-by-the-provider)) |
| **Preferences** | everyone | Theme (*Auto*, the default, follows the system light/dark setting; or always *Light* / *Dark*), accent colour (*Blue*, the default, *Purple*, *Teal*, *Green*, *Orange*, *Pink*, or *Custom*: any colour from a picker or a hex code such as `#2f6fde`, used as-is in light and dark theme, with black or white button text, whichever is more readable) and whether to be emailed when a ticket is assigned to you (on by default). Saved to your account, so they follow you to any browser. The ticket list's status filter and *Top-level only* tickbox are remembered the same way |
| **Users** | admins | Add users (with or without a password), edit profiles, manage their groups, disable or delete them, reset or remove passwords, unlink SSO identities. Deleted users' tickets stay, with no creator or assignee. Emails are unique. Fields managed by an identity provider can't be edited, not even by admins. The *Let users change their own email* toggle (off by default) lives here; an email a user sets themselves is flagged on their page with a **Confirm email** button, because SSO won't link by it until an admin confirms it. The built-in *OneTicket* system user, which opens tickets for health checks and webhooks, is never listed and can't be edited, given a password, added to groups, assigned or signed in as |
| **Groups** | admins | Create, rename and delete groups, manage members, mark a group as granting admin or as an **assignment group** (tickets can be assigned to it; see [assignment groups](02-tickets.md#assignment-groups)), map OIDC groups to it |
| **Personalisation** | admins | The instance's **title** (browser tab and top-left; up to 60 characters; empty for *OneTicket*), unless `ONETICKET_TITLE` sets it ([configuration](01-installation.md#configuration-env)). And a **logo** shown before the title: PNG, JPEG, GIF or WebP up to 1 MB (no SVG). Without a logo, a rounded square in the accent colour shows the first letter of the site's base domain (`ticket.nonprod.example.xyz` → **E**, `example.co.uk` → **E**; for an IP address, the title's) |
| **Configuration Items** | admins | The kinds a [CI](06-cis.md) can be (Service, Server, …). A kind in use can be renamed but not deleted |
| **Tickets** | admins | *Close resolved tickets after* N days (default 7, 1–365), see [resolved and closed](02-tickets.md#resolved-and-closed); and the *Default assignment group* new tickets get when none is chosen, see [assignment groups](02-tickets.md#assignment-groups); whether to *Send satisfaction surveys* (off by default), see [satisfaction surveys](02-tickets.md#satisfaction-surveys); and the [priority](02-tickets.md#priority) mode (suggested or automatic) and matrix |
| **Recurring tickets** | admins | Templates that open a ticket on a schedule; see [recurring tickets](02-tickets.md#recurring-tickets) |
| **OIDC providers** | admins | Add and configure single sign-on providers; see [Authentication and SSO](08-authentication.md) |
| **Email (SMTP)** | admins | The outgoing mail server (host, port, STARTTLS / TLS / none, login, from address) and a *Send test email* button. Public notes and assignment emails are sent through it |
| **Email in** | admins | The IMAP mailbox OneTicket reads (host, port, TLS or none, login, folder, how often), the group new tickets go to, and whether unknown senders become contacts. *Check now* and the latest emails read; see [Email in](02-tickets.md#email-in) |
| **Public note email** | admins | The greeting (`{name}` is the contacts' names, e.g. "Ann and Bob") and signature around public notes |
| **Health checks** | admins | URL monitors and webhooks; see [Health checks and webhooks](10-health-checks.md) |
| **Outgoing webhooks** | admins | Ticket events posted to Slack, Discord, ntfy or any URL; see [Outgoing webhooks](10-health-checks.md#outgoing-webhooks) |

## Stored secrets

Secrets such as the SMTP password are encrypted with XChaCha20-Poly1305 before they're stored and are never returned by the API (they are write-only). The key is `SECRET_KEY`, or `secret.key` next to the database.

**Back up `secret.key` with the database**: without it saved secrets can't be decrypted and have to be re-entered.
