# OneTicket

A simple ticketing system built around **cascading tickets**. There is only one
ticket type: any ticket can spawn child tickets, which can spawn their own, to
any depth. Ticket IDs look like `TICK00001`.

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

Auth is pluggable (`backend/src/auth/`):

- `session.rs` is provider-agnostic: any provider finishes by calling
  `session::start(user_id)`, which sets an HttpOnly session cookie.
- `local.rs` is username + password. Passwords are hashed with argon2id and a
  random per-user salt (stored in the PHC string in `users.password_hash`).
- `GET /api/auth/providers` tells the login page which methods to show.
  Password providers render a form, redirect providers render a button.

OIDC (e.g. PocketID) will be added as `oidc.rs`, matching users on
`users.auth_provider` + `users.external_subject`, which already exist in the schema.

## Settings

`/settings` in the UI:

- **My profile** (everyone): name, email, job title, department, phone, and change your own password.
- **Users** (admins): add users, edit their profile, make them admin, disable them (they keep their ticket history but can't sign in), and reset their password. Resetting a password signs that user out everywhere.
- **Groups** (admins): create, rename and delete groups and manage members.
- **Email (SMTP)** (admins): the outgoing mail server (host, port, STARTTLS / TLS / none, login, from address) and a *Send test email* button. Nothing sends mail yet; `smtp::send()` is there for features to use.

Secrets such as the SMTP password are encrypted with XChaCha20-Poly1305 before they're stored and are never returned by the API. The key is `SECRET_KEY`, or `secret.key` next to the database. **Back up `secret.key` with the database**: without it saved secrets can't be decrypted and have to be re-entered.

## API

| Method | Path | Notes |
| --- | --- | --- |
| GET | `/api/health` | Liveness |
| GET | `/api/auth/providers` | Available login methods |
| POST | `/api/auth/local/login` | `{username, password}` |
| POST | `/api/auth/logout` | |
| GET | `/api/auth/me` | Current user |
| GET / POST | `/api/users` | List users / create user (admin) |
| GET / PATCH | `/api/users/{id}` | User with groups / update profile (self or admin); `is_admin`, `is_active` admin only |
| PUT | `/api/users/{id}/password` | `{new_password, current_password?}`; current password required for your own, admins can reset anyone's |
| GET / POST | `/api/groups` | List groups / create (admin) |
| GET / PATCH / DELETE | `/api/groups/{id}` | Group with members / rename / delete (admin) |
| PUT / DELETE | `/api/groups/{id}/members/{user_id}` | Add / remove member (admin) |
| GET / PUT | `/api/smtp` | SMTP settings (admin). `password` is write-only; empty keeps it, `clear_password: true` removes it |
| POST | `/api/smtp/test` | `{to?}` sends a test email with the saved settings (admin); defaults to your own email |
| GET | `/api/tickets?status=&parent=` | `parent=none` for top-level, or a ticket ID for its children |
| POST | `/api/tickets` | `{title, description?, parent_id?, assignee_id?}` |
| GET | `/api/tickets/TICK00001` | Ticket plus `ancestors` and `children` |
| PATCH | `/api/tickets/TICK00001` | Any of `title`, `description`, `status`, `assignee_id` (null unassigns) |

Statuses: `open`, `in_progress`, `blocked`, `resolved`, `closed`.

## Development

```sh
# backend (needs Rust)
cd backend && COOKIE_SECURE=false DB_PATH=./dev.db STATIC_DIR=../frontend/dist \
  ADMIN_USERNAME=admin ADMIN_PASSWORD=change-me-please cargo run
# frontend with hot reload, proxies /api to :8470
cd frontend && npm install && npm run dev
```
