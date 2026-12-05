# Health checks and webhooks

OneTicket can open and resolve tickets by itself when a service goes down and comes back, either by polling URLs or by receiving webhooks.

## URL checks

Admins paste one or more URLs (one per line) under **Settings → Health checks**. OneTicket requests each with a `GET` on its own schedule and shows its status (*pending*, *up*, *down* or *paused*), when it was last checked and what it got.

- **Check every** (default 60 s, at least 10 s) and **timeout** (default 10 s, at most 60 s and no longer than the interval).
- **Expected status**: the HTTP status that counts as up. Empty means any 2xx. Redirects are followed (up to 5) first, and TLS certificates are verified.
- **Failures before down** (default 3): a URL is only declared down after this many failed checks in a row, so one blip doesn't open a ticket.

When a URL goes down, a ticket *"{name} is down"* is opened with the error, in the name of the admin who added the check. The first good check after that resolves it (applying the usual [resolve rules](02-tickets.md#resolve-rules)) and adds an internal note from *Health check*.

- A check never has more than one open ticket. If someone resolves or closes it while the URL is still down, no new one is opened until the URL has come back and gone down again.
- Pausing or deleting a check leaves its ticket as it is.
- *Check now* runs a check straight away; it counts like a scheduled one.

## Webhooks

A **webhook** check lets another system tell OneTicket when a service goes down or comes back, instead of OneTicket polling it. Add one under **Settings → Health checks → Webhooks** and give the caller its secret URL, `https://<PUBLIC_URL>/api/webhooks/<token>`. Anyone with the URL can open and resolve tickets for it, so keep it secret; *New URL* replaces it.

The caller can't know ticket numbers, so OneTicket tracks each **service** the webhook reports on by name.

- When a service is reported down, a ticket *"{service} is {status}"* (e.g. *"Plex is unhealthy"*) is opened in the name of the admin who added the webhook, unless that service already has one open.
- When it's reported up again, the ticket is resolved with an internal note.
- A status change while it's down (*degraded* → *unhealthy*) is noted on the ticket; repeats are not.
- As with URL checks, if someone resolves or closes the ticket while the service is still down, no new ticket is opened until it has come back and gone down again.
- The last 50 calls per webhook are listed with what OneTicket did, and with the body that was sent.

### Pangolin

1. In Pangolin, open **Alerting → Create Rule**.
2. Choose the source (resources, sites or health checks) and the *… status changes* trigger, so one rule reports both down and up.
3. Add a **Webhook** action with method POST and the OneTicket URL, and leave the body template off.

Pangolin's *send test alert* shows up in the webhook's recent calls without opening a ticket.

Pangolin refuses some webhook hosts: `localhost`, `host.docker.internal`, `gerbil`, `traefik`, `badger` and its own internal hostname. Loopback and link-local IPs are refused too. Pangolin still saves such a URL, but every alert then fails, and its log shows `failed to send alert webhook ... URL not allowed`. From inside the Pangolin container, the public name may not reach OneTicket either. Any other address that reaches OneTicket works, since only the `/api/webhooks/<token>` part matters. Two examples: the gateway of Pangolin's Docker network (`http://172.x.0.1:8470/...`, find it with `docker network inspect`), or `http://oneticket:8470/...` when both containers share a Docker network. If no real alert ever shows up in the webhook's recent calls, check Pangolin's log first.

Services are named by kind and name in Pangolin (`resource:plex`), so renaming one there starts a new service in OneTicket.

### Other tools

Any of these formats work:

- JSON: `{"service": "VPN", "status": "down", "message": "no route"}`
- Query parameters on a GET or POST: `?service=VPN&status=up`
- An Uptime Kuma webhook.

Statuses like *down*, *offline*, *unhealthy*, *degraded*, *critical* and *firing* count as down. *up*, *online*, *healthy*, *ok* and *resolved* count as up. Anything else is logged and ignored. `?service=` overrides a body in another format.
