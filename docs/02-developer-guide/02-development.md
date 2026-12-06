# Development

How to build, test and release OneTicket, and the working rules for changes.

## Building and testing

Production never builds: it runs released images from GHCR and updates itself (see [Installation](../01-user-guide/01-installation.md#automatic-updates)). Never build, check out branches or run tests in the production directory. Work in a separate non-production checkout.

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
- Deploy to 8470 only from `main`, after the PR is merged, and back up the database first (see [Upgrading](../01-user-guide/01-installation.md#upgrading)).
- Never remove or replace the `oneticket` container for a test.

## Working rules

- One branch and one PR per request, branched from an up-to-date `main`.
- Small commits: each does one thing, and its message explains what and why.
- PRs must be mergeable and easy to read: rebase onto `main` if it moved, keep unrelated changes out, and describe the change and how it was tested. Open PRs with `gh pr create`.
- Parallel work uses git worktrees (`git worktree add`), one per branch.
- When behaviour, configuration or the API changes, update these docs (and the repository `README.md` if it affects installation or configuration) in the same piece of work.

## Releasing

Versions follow SemVer and are bumped in the PR (`backend/Cargo.toml`, `Cargo.lock`, `frontend/package.json`, `package-lock.json`). After the PR merges, tag the merge commit `vX.Y.Z`, push the tag and create the GitHub release. The tag build publishes the image as `X.Y.Z`, `X.Y` and `latest`, and production's label-based updater picks it up within a few minutes (OneTicket backs up the database before migrating).

## Tests

- `scripts/check.sh` runs all the tests quietly: backend `cargo test`, frontend `npm test` (vitest, in `frontend/src/__tests__/`) and the frontend build. It prints one line per step and only the details of failures, and uses Docker when cargo or npm can't build locally. `scripts/check.sh backend` or `frontend` runs one half.
- A pre-push hook (`.githooks/pre-push`) runs it before every push that changes more than docs. Turn it on once per clone: `git config core.hooksPath .githooks`. Skip once with `git push --no-verify`.
- The *Tests* workflow (`.github/workflows/tests.yml`) runs the same steps on every pull request and on `main`. Its actions are pinned to commit SHAs; `actions/checkout` must be v7 or later, as the repository uses SHA-256 object IDs.
- New behaviour gets tests in the same pull request.
