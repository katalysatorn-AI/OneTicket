# Development

How the code is laid out and how to work on it. Coding agents also read `CLAUDE.md` in the repository, which points here.

## Stack

- **Backend:** Rust (axum 0.8, sqlx 0.8 with SQLite, tokio) in `backend/`.
- **Frontend:** Vue 3 + vue-router + Vite, plain JavaScript, in `frontend/`.
- **Deploy:** one Docker image (multi-stage `Dockerfile`), one port, `8470`, published to `ghcr.io/katalysatorn/oneticket` by `.github/workflows/docker.yml`. The backend serves the API under `/api` and the built SPA for everything else, falling back to `index.html` for client-side routes.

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
- New API endpoints get a method in `frontend/src/api.js` and a row in the [API reference](08-api.md).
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

## Building and testing

Production never builds: it runs released images from GHCR and updates itself (see [Installation](01-installation.md#automatic-updates)). Never build, check out branches or run tests in the production directory. Work in a separate non-production checkout.

With Docker (the usual path; Rust and Node may not be installed on the host), a full build is the check that backend and frontend compile. In the non-production checkout, set `COMPOSE_FILE=compose.yml:compose.build.yml` in `.env`, plus its own `ONETICKET_PORT`, `ONETICKET_DATA_DIR` and `ONETICKET_CONTAINER`:

```sh
docker compose build
docker compose up -d        # GET /api/health returns ok
```

Never point a development build at production data. Migrations run on start and can't be undone, so a branch that adds one breaks production with `migration N was previously applied but is missing in the resolved migrations` until it merges. Test on a copy of the database.

Without Docker:

```sh
cd backend && cargo test            # unit tests (tickets, notes, crypto, search, ...)
cd backend && cargo fmt --check && cargo clippy --all-targets   # both should be clean
cd backend && COOKIE_SECURE=false DB_PATH=./dev.db STATIC_DIR=../frontend/dist \
  ADMIN_USERNAME=admin ADMIN_PASSWORD=change-me-please cargo run
cd frontend && npm install && npm run dev     # hot reload, proxies /api to :8470
cd frontend && npm run build                  # production build into dist/
```

### Live data vs. test instances

The container on port **8470** serves the real database in `./data`. Treat it as live.

- **Never run a branch build against `./data`.** Migrations run on start and can't be undone. A branch that adds one breaks `main` with `migration N was previously applied but is missing in the resolved migrations` until that branch merges. This took OneTicket down once (migration 12, PR #20).
- **Test branches on a throwaway instance**, with a copy of the database, another port and another container name:

  ```sh
  mkdir -p /tmp/ot-e2e && cp data/oneticket.db /tmp/ot-e2e/ && sudo chown -R 10001 /tmp/ot-e2e
  docker run --rm -d --name oneticket-e2e -p 8471:8470 --env-file .env \
    -e DB_PATH=/data/oneticket.db -v /tmp/ot-e2e:/data <image>
  ```

  Copy `secret.key` too if the test needs stored secrets, such as the SMTP password.
- Deploy to 8470 only from `main`, after the PR is merged, and back up the database first (see [Upgrading](01-installation.md#upgrading)).
- Never remove or replace the `oneticket` container for a test.

## Working rules

- One branch and one PR per request, branched from an up-to-date `main`.
- Small commits: each does one thing, and its message explains what and why.
- PRs must be mergeable and easy to read: rebase onto `main` if it moved, keep unrelated changes out, and describe the change and how it was tested. Open PRs with `gh pr create`.
- Parallel work uses git worktrees (`git worktree add`), one per branch.
- When behaviour, configuration or the API changes, update these docs (and the repository `README.md` if it affects installation or configuration) in the same piece of work.

## Releasing

Versions follow SemVer and are bumped in the PR (`backend/Cargo.toml`, `Cargo.lock`, `frontend/package.json`, `package-lock.json`). After the PR merges, tag the merge commit `vX.Y.Z`, push the tag and create the GitHub release. The tag build publishes the image as `X.Y.Z`, `X.Y` and `latest`, and production's auto-updater picks it up within `ONETICKET_UPDATE_INTERVAL`.

## Tests

- `scripts/check.sh` runs all the tests quietly: backend `cargo test`, frontend `npm test` (vitest, in `frontend/src/__tests__/`) and the frontend build. It prints one line per step and only the details of failures, and uses Docker when cargo or npm can't build locally. `scripts/check.sh backend` or `frontend` runs one half.
- A pre-push hook (`.githooks/pre-push`) runs it before every push that changes more than docs. Turn it on once per clone: `git config core.hooksPath .githooks`. Skip once with `git push --no-verify`.
- The *Tests* workflow (`.github/workflows/tests.yml`) runs the same steps on every pull request and on `main`. Its actions are pinned to commit SHAs; `actions/checkout` must be v7 or later, as the repository uses SHA-256 object IDs.
- New behaviour gets tests in the same pull request.
