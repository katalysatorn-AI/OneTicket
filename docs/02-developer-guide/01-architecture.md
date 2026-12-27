# Architecture

How the code is laid out and the rules it follows. Coding agents also read `CLAUDE.md` in the repository.

## Stack

- **Backend:** Rust (axum 0.8, sqlx 0.8 with SQLite, tokio) in `backend/`.
- **Frontend:** Vue 3 + vue-router + Vite, plain JavaScript, in `frontend/`.
- **Deploy:** one Docker image (multi-stage `Dockerfile`), one port, `8470`, published to `ghcr.io/katalysatorn-ai/oneticket` by `.github/workflows/docker.yml`. The backend serves the API under `/api` and the built SPA for everything else, falling back to `index.html` for client-side routes.

## Layout

```
backend/
  migrations/NNNN_name.sql   sqlx migrations, run at startup (db.rs)
  src/main.rs                AppState, router wiring
  src/config.rs              env vars -> Config
  src/error.rs               AppError / AppResult, JSON {"error": "..."}
  src/auth/                  session.rs (cookie, CurrentUser), local.rs,
                             password.rs (argon2id), oidc.rs
  src/tickets.rs notes.rs contacts.rs users.rs groups.rs smtp.rs crypto.rs
  src/images.rs              pasted note / description images
  src/preferences.rs         per-user key/value preferences
  src/monitors.rs            health checks: background checker + admin API
  src/recurring.rs           recurring tickets: schedules, background job, API
  src/webhooks.rs            webhook health checks (Pangolin, Kuma, generic)
  src/search/                global search: query.rs (inline filters), fuzzy.rs
frontend/
  src/api.js                 thin fetch wrapper; every API call goes here
  src/main.js                routes (meta.admin for admin-only pages)
  src/views/, src/views/settings/, src/components/
```

## Conventions

- Each backend module exposes a `router()` nested under `/api/...` in `main.rs`. Handlers take `CurrentUser` to require a session and return `AppResult<T>`; use `users::require_admin` for admin-only endpoints.
- Errors go through `AppError` (`NotFound`, `Unauthorized`, `Forbidden`, `BadRequest`, `Conflict`, `Internal`). Internal errors are logged and returned as a generic message.
- New API endpoints get a method in `frontend/src/api.js` and a row in the [API reference](03-api.md).
- Ticket IDs are formatted and parsed by `tickets::format_id` / `tickets::parse_id`.
- New user preference keys are added in the frontend's `prefs.js`.

## Security rules

- Local passwords use argon2id with a random per-user salt.
- OIDC uses PKCE, single-use state, nonce, and ID token verification against JWKS.
- **Email adoption happens only when the provider says `email_verified` is true**, and can be turned off per provider. Never loosen this.
- Stored secrets are encrypted with XChaCha20-Poly1305 (`crypto.rs`) and are write-only through the API.
- Never commit `.env`, `data/`, `secret.key` or database files.

## Database and migrations

- SQLite, WAL mode, foreign keys on. Migrations run automatically on start via `sqlx::migrate!("./migrations")`.
- Migrations are numbered sequentially: `0001_init.sql`, `0002_...`. Never edit a migration that has been merged; add a new one.
- Before adding a migration, check open branches for numbers already taken, so parallel work doesn't clash:

  ```sh
  git fetch origin && for b in $(git branch -r | grep -v HEAD); do git diff --name-only origin/main...$b -- backend/migrations; done
  ```

  If two branches pick the same number, renumber the one that merges second.

