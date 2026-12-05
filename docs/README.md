---
title: OneTicket
description: A simple self-hosted ticketing system built around cascading tickets. Rust + Vue, one Docker container.
---

# OneTicket

OneTicket is a simple self-hosted ticketing system built around **cascading tickets**. There is only one ticket type: any ticket can have one parent and any number of children, to any depth, and resolve rules can cascade up and down the chain. It runs as a single Docker container (Rust backend, Vue frontend, SQLite) on one port, `8470`, behind your reverse proxy.

Source: `/opt/stacks/oneticket`, managed as a Dockge stack, so the folder name must stay lowercase. The repository `README.md` covers quick start and configuration only; everything else lives here.

## Pages

| Page | What it covers |
|---|---|
| [Installation and configuration](01-installation.md) | Docker setup, `.env` variables, reverse proxy, backups |
| [Tickets](02-tickets.md) | Ticket fields, cascading, resolve rules, notes, markdown and images, assignment emails, notifications |
| [Contacts](03-contacts.md) | The people a ticket is about, and how they differ from users |
| [Service portal](11-service-portal.md) | The requester portal on its own port: forms, variables, who can use them, My tickets |
| [Knowledge base](12-knowledge-base.md) | Articles in folders for staff and the portal's Help articles, the default articles, linking articles from notes |
| [CIs](10-cis.md) | Configuration items: the services, servers and devices tickets are about; kinds, retiring, notes, health checks |
| [Search](04-search.md) | Global fuzzy search and inline filters |
| [Authentication and SSO](05-authentication.md) | Local accounts, OIDC / PocketID setup, how SSO sign-in and email adoption work |
| [Users, groups and settings](06-users-groups-settings.md) | Admin rights, every settings page, stored secrets |
| [Health checks and webhooks](07-health-checks.md) | URL monitoring, webhook checks, Pangolin and Uptime Kuma |
| [API reference](08-api.md) | Every HTTP endpoint |
| [Development](09-development.md) | Code layout, conventions, migrations, building and testing, working rules |

## At a glance

- **Ticket IDs:** `TICK` plus a zero-padded number, at least five digits and always with at least one leading zero: `TICK00001` … `TICK09999`, then `TICK010000`.
- **Statuses:** `open`, `in_progress`, `blocked`, `resolved`, `closed`.
- **CI IDs:** `CI` plus a number, with the same padding rules: `CI00001`.
- **Stack:** Rust (axum 0.8, sqlx 0.8 with SQLite, tokio), Vue 3 + vue-router + Vite, argon2id password hashing, XChaCha20-Poly1305 for stored secrets.
- **Test instance:** the container on port 8470 on this host.
- **License:** source-available under the OneTicket Noncommercial License 1.0.0 (`LICENSE.md` in the repository). Free for personal, hobby, study and research use, and for charities, schools, educational institutions and public research organizations. Commercial and government use needs a paid license.
