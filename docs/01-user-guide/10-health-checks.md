# Health checks and webhooks

OneTicket can open and resolve tickets by itself when a service goes down and comes back, either by polling URLs or by receiving webhooks.

## URL checks

Admins paste one or more URLs (one per line) under **Settings → Health checks**. OneTicket requests each with a `GET` on its own schedule and shows its status (*pending*, *up*, *down* or *paused*), when it was last checked and what it got.

- **Check every** (default 60 s, at least 10 s) and **timeout** (default 10 s, at most 60 s and no longer than the interval).
- **Expected status**: the HTTP status that counts as up. Empty means any 2xx. Redirects are followed (up to 5) first, and TLS certificates are verified.
- **Failures before down** (default 3): a URL is only declared down after this many failed checks in a row, so one blip doesn't open a ticket.

When a URL goes down, a ticket *"{name} is down"* is opened with the error, by the built-in *OneTicket* system user. The first good check after that resolves it (applying the usual [resolve rules](02-tickets.md#resolve-rules)) and adds an internal note from *Health check*.

- A check never has more than one open ticket. When the URL goes down, what happens depends on its last ticket ([the outage rule](#when-a-service-goes-down-again)).
- After the URL comes back, the check keeps the link to its resolved ticket, so the next outage reopens it.
- Pausing or deleting a check leaves its ticket as it is.
- *Check now* runs a check straight away; it counts like a scheduled one.

## When a service goes down again

URL checks and webhooks follow the same rule, based on the last ticket the check opened:

| Last ticket | What happens |
|---|---|
| open, in progress or blocked | It's kept, with a note that the service is down again. |
| resolved | It's **reopened** (back to *open*), with a note saying why. |
| closed, deleted, or none | A **new ticket** is opened. |

So *resolved* means "fixed, unless it comes back", while *closed* is final. A resolved ticket closes by itself after the days set in *Settings › Tickets* ([resolved and closed](02-tickets.md#resolved-and-closed)), so an outage after that opens a new ticket.

## Webhooks

A **webhook** check lets another system tell OneTicket when a service goes down or comes back, instead of OneTicket polling it. Add one under **Settings → Health checks → Webhooks** and give the caller its secret URL, `https://<PUBLIC_URL>/api/webhooks/<token>`. Anyone with the URL can open and resolve tickets for it, so keep it secret; *New URL* replaces it.

The caller can't know ticket numbers, so OneTicket tracks each **service** the webhook reports on by name.

- When a service is reported down, a ticket *"{service} is {status}"* (e.g. *"Plex is unhealthy"*) is opened by the built-in *OneTicket* system user, following [the outage rule](#when-a-service-goes-down-again).
- When it's reported up again, the ticket is resolved with an internal note. The service keeps the link to it, so the next outage reopens it.
- A status change while it's down (*degraded* → *unhealthy*) is noted on the ticket; repeats are not.
- The last 50 calls per webhook are listed with what OneTicket did, and with the body that was sent.

### Pangolin

1. In Pangolin, open **Alerting → Create Rule**.
2. Choose the source (resources, sites or health checks) and the *… status changes* trigger, so one rule reports both down and up.
3. Add a **Webhook** action with method POST and the OneTicket URL, and leave the body template off.

Pangolin's *send test alert* shows up in the webhook's recent calls without opening a ticket.

Pangolin refuses some webhook hosts: `localhost`, `host.docker.internal`, `gerbil`, `traefik`, `badger` and its own internal hostname. Loopback and link-local IPs are refused too. Pangolin still saves such a URL, but every alert then fails, and its log shows `failed to send alert webhook ... URL not allowed`. From inside the Pangolin container, the public name may not reach OneTicket either. Any other address that reaches OneTicket works, since only the `/api/webhooks/<token>` part matters. Two examples: the gateway of Pangolin's Docker network (`http://172.x.0.1:8470/...`, find it with `docker network inspect`), or `http://oneticket:8470/...` when both containers share a Docker network. If no real alert ever shows up in the webhook's recent calls, check Pangolin's log first.

Services are named by kind and name in Pangolin (`resource:plex`), so renaming one there starts a new service in OneTicket.

## Linking checks to CIs

A health check can say which [CI](06-cis.md) it watches. Its outage tickets then come with that CI: it is added when the ticket is opened, reopened or noted, unless the CI is retired.

- **URL checks:** pick the CI in the check's *Edit* form.
- **No CI yet?** When you search for a CI here (for a URL check, or under *Link Configuration Item* for a webhook service) and none matches, **Create "…"** makes one on the spot: give it a kind and an owner group, then **Create and link** creates it with the name you searched for and links it to the check.
- **Webhook services** are linked **by name automatically**: Pangolin names what it reports on (resource *Plex*), so the service links to the one CI called *Plex*, ignoring case, if exactly one CI that isn't retired has that name. Two CIs with the same name: no guess. While a service has no CI, each call tries again, so a CI added later is picked up.
- In the webhook's services table, the **CI** column shows the link and how it was made (*matched by name* or *linked by an admin*). *Link Configuration Item* / *Change* sets it by hand, *Unlink* means "never link", and *Match by name* goes back to automatic. A choice made by hand always wins, and adds the CI to the service's open ticket straight away.
- Pangolin health checks that come with only a number (*health check 4*) can't match by name: link them by hand.
- The webhook's recent calls say when a CI was linked (`linked CI00003`).

### CI tasks

When a webhook reports a service **down** and the service has **no CI** (and an admin hasn't chosen *no CI* for it), OneTicket also opens a separate task ticket, *"Create a Configuration Item for {service}"*, opened by the system user in the default assignment group. One task per service: repeated outages don't open more, and another is opened only if the task ticket is deleted.

The task ticket has a **Configuration Item for this service** card:

- **Create a new CI**, with the service's name filled in, a kind and an owner group (the usual [CI rules](06-cis.md#who-can-do-what) apply), or
- **Link an existing CI.**

Either way the service is linked to the CI (as an admin's choice, so it sticks), the CI is added to the service's open outage ticket, and the task is resolved with a note. Admins can choose **no CI** instead. The task also resolves itself when the service is linked in Settings, or when a CI with the service's name matches it on a later alert.

### Other tools

Any of these formats work:

- JSON: `{"service": "VPN", "status": "down", "message": "no route"}`
- Query parameters on a GET or POST: `?service=VPN&status=up`
- An Uptime Kuma webhook.

Statuses like *down*, *offline*, *unhealthy*, *degraded*, *critical* and *firing* count as down. *up*, *online*, *healthy*, *ok* and *resolved* count as up. Anything else is logged and ignored. `?service=` overrides a body in another format.

### CIs in maintenance

While a check's CI has the status **maintenance**, its outages open no tickets. When a URL check or webhook service linked to it goes down, OneTicket writes a **note on the CI** instead, e.g. *URL check "Plex": https://plex.example.com is down (timeout). No ticket opened: this CI is in maintenance.*, and another when it's back up. Repeats of the same outage add nothing.

- No ticket is opened, reopened or noted during maintenance. An outage ticket that was still open from before is resolved as usual when the service comes back.
- The webhook log says *down during maintenance of CI00042; logged on the CI, no ticket*.
- The health checks page shows a **maintenance** badge next to the check's CI, and the CI's page says it is in maintenance.
- Set the CI back to *active* to get tickets again.

## Outgoing webhooks

*Settings › Outgoing webhooks* posts ticket events to Slack, Discord, ntfy or any URL (the other direction from the incoming webhooks above).

- **Events:** a ticket is **opened**, its **group or assignee** changes, its **status** changes, or it is **due soon** / **overdue** (SLA, once per due date). Every way a ticket changes counts: the app, bulk edit, the service portal, email in, health checks and resolve rules. A new ticket's group and assignee are part of its "opened" event.
- **Filters:** each webhook picks its events and can be limited to one group and to a priority (e.g. P2 or more urgent).
- **Formats:**
  - **Slack** (incoming webhook URL): one message, the ticket number linked to the ticket (with `PUBLIC_URL` set).
  - **Discord** (channel webhook URL): one message; mentions are switched off, so a title can't ping `@everyone`.
  - **ntfy** (topic URL): the details as the message, with a title, a priority (P1 or overdue 5, P2 or due soon 4, P3 3, P4 2) and a click link.
  - **JSON** (any URL): `{event, test, ticket: {id, title, status, priority, group, assignee, url}, change: {field, from, to}, actor, text}`, with `X-OneTicket-Event: ticket.created` etc. With a signing secret, `X-OneTicket-Signature: sha256=<hex HMAC-SHA256 of the body>`.
- Posts go out in the background, with up to three tries (now, after 5 s and 30 s). Each webhook shows its last result; **Send test** posts a made-up `TEST` event.
- URLs and secrets are stored encrypted and never shown again (only the scheme and host), since Slack and Discord URLs are secrets themselves.
