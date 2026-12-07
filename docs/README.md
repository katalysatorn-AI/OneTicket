---
title: OneTicket
description: A simple self-hosted ticketing system built around cascading tickets. Rust + Vue, one Docker container.
---

# OneTicket

OneTicket is a simple self-hosted ticketing system built around **cascading tickets**. There is only one ticket type: any ticket can have one parent and any number of children, to any depth, and resolve rules can cascade up and down the chain. It runs as a single Docker container (Rust backend, Vue frontend, SQLite) on one port, `8470`, behind your reverse proxy.

The repository `README.md` covers quick start and configuration only; everything else lives here.

## Sections

1. **[User guide](01-user-guide/README.md)**: for people who run OneTicket themselves. Install with Docker, configure and back up, and use tickets, contacts, the service portal, the knowledge base, CIs, search, sign-in, settings and health checks.
2. **[Developer guide](02-developer-guide/README.md)**: for developers and agents. Architecture and code layout, conventions and security rules, building, testing and releasing, and the HTTP API.

## At a glance

- **Ticket IDs:** `TICK` plus a zero-padded number, at least five digits and always with at least one leading zero: `TICK00001` … `TICK09999`, then `TICK010000`.
- **Statuses:** `open`, `in_progress`, `blocked`, `resolved`, `closed`.
- **CI IDs:** `CI` plus a number, with the same padding rules: `CI00001`.
- **Stack:** Rust (axum 0.8, sqlx 0.8 with SQLite, tokio), Vue 3 + vue-router + Vite, argon2id password hashing, XChaCha20-Poly1305 for stored secrets.
- **License:** source-available under the Katalysatorn Noncommercial License 1.0.0 (`LICENSE.md` in the repository). Free for personal, hobby, study and research use, and for charities, schools, educational institutions and public research organizations. Commercial and government use needs a paid license.
