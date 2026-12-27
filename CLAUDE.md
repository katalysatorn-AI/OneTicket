# CLAUDE.md

Guidance for Claude Code when working in this repository.

Documentation lives in two places:

- `README.md`: short, for people who want to run OneTicket themselves
  (features, quick start, `.env` configuration, reverse proxy, backups).
  Keep it concise; don't add feature detail or the API there.
- **`docs/`** (served by docs-hub as project `oneticket`): the full
  documentation, in two sections. `docs/01-user-guide/` is for people who
  run and use OneTicket: `01-installation`, `02-tickets`, `03-contacts`,
  `04-service-portal`, `05-knowledge-base`, `06-cis`, `07-search`,
  `08-authentication`, `09-users-groups-settings`, `10-health-checks`.
  `docs/02-developer-guide/` is for developers and agents:
  `01-architecture`, `02-development`, `03-api`. Read it for detail. Put
  setup and usage in the user guide, internals in the developer guide.

## Response style

Caveman mode is **on by default** in this repo, to save tokens: follow
`.claude/skills/caveman/SKILL.md` in every reply, from the first message,
until the user says "stop caveman" or "normal mode". It shortens chat
replies only. Code, comments, commits, PRs, README and memory files stay in
normal prose, as the skill's "When to break the rules" says.

## Product

OneTicket is a simple ticketing system built around **cascading tickets**.
There is deliberately **only one ticket type**, to keep things simple for both
users and resolvers.

- Any ticket can have at most one parent and any number of children, to any
  depth. Inserting a new parent puts it between the ticket and its current
  parent, so the chain never breaks.
- Ticket IDs are `TICK` plus a zero-padded number: `TICK00001`
  (`tickets::format_id` / `tickets::parse_id`). At least five digits, always
  with at least one leading zero: `TICK09999`, then `TICK010000`.
- Statuses: `open`, `in_progress`, `blocked`, `resolved`, `closed`.
- Per-ticket resolve rules cascade down (resolve children) and up (resolve
  when all children are done).
- **Contacts.** A contact is the affected person / caller on a ticket: a
  name and optional unique email. Contacts themselves never sign in and have
  no groups. **Every user is also a contact** (`contacts.user_id`, kept in
  step with the user by triggers); contacts without a user are callers who
  never sign in. Public notes are emailed to the ticket's contact.
  Staff can email a contact a **single-use link** (`contact_access.rs`)
  that opens the ticket on the service portal for a day: public notes and
  replies only, never anything else. Only token hashes are stored.
- **Service portal** (`portal.rs`, `frontend/src/portal/`): a separate,
  simpler app on its own port where users (local or OIDC) raise tickets from
  admin-made forms or a general request, and follow their own tickets. It
  has its own session cookie and serves only `/api/portal`, sign-in and
  branding, never the staff API. Forms can be limited to groups.
- Admin rights come from group membership. The app refuses any change that
  would leave no active administrator.

## Stack and layout

- **Backend:** Rust (axum 0.8, sqlx 0.8 with SQLite, tokio). `backend/`
- **Frontend:** Vue 3 + vue-router + Vite, plain JS. `frontend/`
- **Deploy:** one Docker image (multi-stage `Dockerfile`), two ports: `8470`
  (the app) and `8480` (the service portal, `PORTAL_PORT`). The backend
  serves the API under `/api` and the built SPA for everything else, falling
  back to `index.html` (portal: `portal.html`) for client-side routes.
  Production publishes 8470/8480.

```
backend/
  migrations/NNNN_name.sql   sqlx migrations, run at startup (db.rs)
  src/main.rs                AppState, router wiring
  src/config.rs              env vars -> Config
  src/error.rs               AppError / AppResult, JSON {"error": "..."}
  src/auth/                  session.rs (cookie, CurrentUser), local.rs,
                             password.rs (argon2id), oidc.rs
  src/tickets.rs notes.rs contacts.rs users.rs groups.rs smtp.rs crypto.rs
  src/monitors.rs            health checks: background checker + admin API
  src/recurring.rs           recurring tickets: schedules, background job, API
  src/webhooks.rs            webhook health checks (Pangolin, Kuma, generic)
  src/search/                global search: query.rs (inline filters), fuzzy.rs
frontend/
  src/api.js                 thin fetch wrapper; every API call goes here
  src/main.js                routes (meta.admin for admin-only pages)
  src/views/, src/views/settings/, src/components/
```

Conventions:

- Each backend module exposes a `router()` nested under `/api/...` in
  `main.rs`. Handlers take `CurrentUser` to require a session and return
  `AppResult<T>`; use `users::require_admin` for admin-only endpoints.
- Errors go through `AppError` (`NotFound`, `Unauthorized`, `Forbidden`,
  `BadRequest`, `Conflict`, `Internal`). Internal errors are logged and
  returned as a generic message.
- New API endpoints get a method in `frontend/src/api.js` and a row in the
  API reference (`docs/02-developer-guide/03-api.md`).

## Auth and security

- Auth is pluggable; every method ends with `session::start(user_id)`, which
  sets an HttpOnly session cookie. The rest of the app only sees a user.
- **API tokens** (`tokens.rs`): `Authorization: Bearer ot_…` on the staff
  API acts as the token's user (`CurrentUser` checks it first). Personal
  tokens act as their maker; service tokens act as a *service account*
  (`users.is_service`), which can't sign in, isn't a contact and doesn't
  count as an admin left. Tokens expire, are stored hashed, can't make
  tokens, and are ignored by the service portal.
- **Local:** username + password hashed with **argon2id** and a random
  per-user salt.
- **OIDC** (e.g. **PocketID**): providers configured in Settings, with PKCE,
  single-use state, nonce, and ID token verification against JWKS.
  **Email adoption** (linking an SSO sign-in to an existing user by email)
  happens **only when the provider says `email_verified` is true**, and can
  be turned off per provider. Never loosen this.
- Stored secrets (e.g. the SMTP password) are encrypted with
  XChaCha20-Poly1305 (`crypto.rs`) using `SECRET_KEY`, or `secret.key` next
  to the database if that is unset. Secrets are write-only through the API.

## Database and migrations

- SQLite, WAL mode, foreign keys on. Migrations run automatically on start
  via `sqlx::migrate!("./migrations")`.
- Migrations are numbered sequentially: `0001_init.sql`, `0002_...`. Never
  edit a migration that has been merged; add a new one.
- Before adding a migration, check open branches for numbers already taken,
  so parallel work doesn't clash:
  `git fetch origin && for b in $(git branch -r | grep -v HEAD); do git diff --name-only origin/main...$b -- backend/migrations; done`
  If two branches pick the same number, renumber the one that merges second.

## Running, building, testing

Configuration lives in `.env` (copy `.env.example`). Variables:
`ONETICKET_PORT` (host port, default 8470), `ONETICKET_DATA_DIR` (host dir
for `oneticket.db`, writable by UID 10001), `PUBLIC_URL` (used for the OIDC
callback), `ADMIN_USERNAME` / `ADMIN_PASSWORD` (initial admin, first start
only), `COOKIE_SECURE` (`false` only for plain-HTTP local testing),
`SESSION_DAYS`, `SECRET_KEY`, `RUST_LOG`. Inside the container `PORT`,
`DB_PATH` and `STATIC_DIR` are set by the Dockerfile / compose file.

Production runs the published image, never a local build:

- GitHub Actions (`.github/workflows/docker.yml`) builds
  `ghcr.io/katalysatorn-ai/oneticket`: `X.Y.Z`, `X.Y`, `X` and `latest` from a
  release tag `vX.Y.Z`, `edge` from `main`. So a release is: merge, tag the
  merge commit, push the tag.
- `compose.yml` runs that image (`ONETICKET_TAG`, default `latest`).
  It carries the label `autoupdate.enable=true`: production's shared updater
  (katalysatorn/autoupdate, its own stack on the PC) pulls every few minutes
  and recreates the container. On start, before pending migrations, the app
  backs up the database to `data/backups/` (`db.rs`, `BACKUP_KEEP`).
- The production directory (`/opt/stacks/oneticket`, data in `./data`) is a
  plain deploy folder, not a git checkout: `compose.yml`,
  `.env` and `data/`. **Never build, check out
  branches or run tests there.** Develop in your own clone (`~/r/OneTicket`).
- There is no non-production instance. Each PR gets a temporary test instance
  instead (see below).

Development builds from source with
`COMPOSE_FILE=compose.yml:compose.build.yml` in `.env`, which also renames
the container (`ONETICKET_CONTAINER`, default `oneticket-dev`) so it can
never replace production:

```sh
cp .env.example .env    # set COMPOSE_FILE=compose.yml:compose.build.yml, a port and a data dir
mkdir -p data && sudo chown 10001 data
docker compose up -d --build
```

Without Docker:

```sh
cd backend && cargo test            # unit tests (tickets, notes, crypto)
cd backend && COOKIE_SECURE=false DB_PATH=./dev.db STATIC_DIR=../frontend/dist \
  ADMIN_USERNAME=admin ADMIN_PASSWORD=change-me-please cargo run
cd frontend && npm install && npm run dev     # hot reload, proxies /api to :8470
cd frontend && npm run build                  # production build into dist/
```

If `cargo` is not available, a full `docker compose build` is the check that
the backend and frontend compile. `GET /api/health` returns `ok`.

### Tests

- `scripts/check.sh` runs everything quietly: backend `cargo test`, frontend
  `npm test` (vitest, `frontend/src/__tests__/`) and the frontend build. It
  prints one line per step and only the details of failures, and uses Docker
  when cargo or npm can't build here. Run it before every commit and PR.
- The pre-push hook in `.githooks/` runs it on every push that changes more
  than docs. Turn it on once per clone: `git config core.hooksPath .githooks`.
- `.github/workflows/tests.yml` runs the same steps on every pull request and
  on `main`.
- New behaviour gets tests in the same PR: Rust unit tests next to the code
  (`#[cfg(test)]`, with an in-memory migrated database where SQL is
  involved), frontend tests for logic in `src/*.js`.

The production container (`oneticket`, port **8470**) serves the real
database. Treat that data as live:

- **Never run a branch build against production data.** Migrations run on
  start and can't be undone, so a branch that adds one breaks `main` with
  `migration N was previously applied but is missing in the resolved
  migrations` until the branch merges. This took OneTicket down twice.
- **Test every PR on a test instance on the PC (`phiseus`):** build the
  branch's image there, and run it with its own scratch data directory, a free
  port and a container name like `oneticket-pr<N>`, e.g.
  `docker run -d --name oneticket-pr<N> -p <port>:8470 -e COOKIE_SECURE=false -e DB_PATH=/data/oneticket.db -v <scratch dir>:/data <image>`.
  Add `[Example]` data through the app's API or UI to show the change, give
  the user `http://phiseus:<port>` and the example links, and merge only after
  the user says it is good. Then remove the instance and its data. Never copy
  production data into it unless the user asks.
- Production only ever gets released images, through the auto-updater, which
  backs up the database first. Never remove or replace the `oneticket`
  container by hand, and never for a test.

## Working rules

- **One branch and one PR per request**, branched from an up-to-date `main`.
- **Small commits.** Each commit does one thing, and its message explains
  what it does and why.
- **PRs must be mergeable and easy to read.** Rebase or merge `main` if it
  moved, keep unrelated changes out, and describe the change and how it was
  tested. Open PRs with `gh pr create`.
- **Parallel work uses git worktrees** (`git worktree add`), one per branch,
  so separate pieces of work never share a working tree.
- When behaviour, configuration or the API changes, update the matching
  page under `docs/` in the same PR, and `README.md` only if it affects
  installation or configuration. docs-hub shows `docs/` from `main` after the
  merge.
- Never commit `.env`, `data/`, `secret.key` or database files.
