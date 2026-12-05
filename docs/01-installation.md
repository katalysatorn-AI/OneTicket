# Installation and configuration

OneTicket ships as one Docker image, `ghcr.io/katalysatorn/oneticket`, that serves the API under `/api` and the built single-page app for everything else, on port `8470`. GitHub Actions builds it from the repository's `Dockerfile`.

## Run with Docker Compose

You only need `compose.yml` and `.env.example` from the repository:

```sh
cp .env.example .env                      # edit ADMIN_PASSWORD, ports, data dir
mkdir -p data && sudo chown 10001 data    # the container runs as UID 10001
docker compose up -d
```

Open `http://localhost:8470` (or whatever `ONETICKET_PORT` is) and sign in with the admin from `.env`. The admin is only created when the database has no users; remove `ADMIN_PASSWORD` from `.env` after the first start.

`GET /api/health` returns `ok` once the app is up.

## Image tags

`ONETICKET_TAG` in `.env` picks the image:

| Tag | Built from |
| --- | --- |
| `latest` (default) | The newest release |
| `0.3`, `0.3.0` | A release line or one exact release |
| `edge`, `sha-<short>` | `main`, unreleased |

Releases are git tags `vX.Y.Z`; pushing one publishes `X.Y.Z`, `X.Y` and `latest`.

## Compose files

`compose.yml` runs the published image. Add extra files with `COMPOSE_FILE` in `.env` (separated by `:`):

- **`compose.autoupdate.yml`**: updates OneTicket by itself. See [Automatic updates](#automatic-updates).
- **`compose.build.yml`**: builds the image from the checkout instead of pulling it, for development. It also renames the container (`ONETICKET_CONTAINER`, default `oneticket-dev`), so a development instance never replaces production.

## Configuration (`.env`)

| Variable | Default | Purpose |
| --- | --- | --- |
| `ONETICKET_PORT` | `8470` | Host port the app is published on |
| `ONETICKET_DATA_DIR` | `./data` | Host directory holding `oneticket.db`; must be writable by UID 10001 |
| `PUBLIC_URL` | – | Public address users reach OneTicket on. Used for the OIDC callback URL, links in emails and webhook URLs. If empty, it is taken from `X-Forwarded-Proto` / `X-Forwarded-Host` |
| `ADMIN_USERNAME` / `ADMIN_PASSWORD` | – | Initial admin, first start only |
| `COOKIE_SECURE` | `true` | Keep `true` behind HTTPS; `false` only for plain-HTTP local testing, otherwise the browser won't send the session cookie |
| `SESSION_DAYS` | `30` | Login session lifetime |
| `ONETICKET_TITLE` | – | This instance's title, shown in the browser tab and the top-left, e.g. `OneTicket (non-prod)`. Overrides the title in *Settings › Personalisation* and locks it there, so an environment keeps its own title even if its database is copied from another |
| `SECRET_KEY` | generated | Base64 of 32 random bytes (`openssl rand -base64 32`) that encrypts stored secrets such as the SMTP password. If unset, one is generated into `secret.key` in the data dir |
| `RUST_LOG` | `info` | Log level |
| `ONETICKET_TAG` | `latest` | Image tag to run, see [Image tags](#image-tags) |
| `COMPOSE_FILE` | `compose.yml` | Extra compose files, see [Compose files](#compose-files) |
| `ONETICKET_DIR` | – | `compose.autoupdate.yml` only, required: absolute path of the directory holding `compose.yml` and `.env` |
| `ONETICKET_UPDATE_INTERVAL` | `300` | `compose.autoupdate.yml` only: seconds between checks for a new image |
| `ONETICKET_KEEP_BACKUPS` | `10` | `compose.autoupdate.yml` only: pre-update database backups to keep |
| `ONETICKET_CONTAINER` | `oneticket-dev` | `compose.build.yml` only: container name |

Inside the container `PORT`, `DB_PATH` and `STATIC_DIR` are set by the Dockerfile and `compose.yml`; you don't normally change them.

## Reverse proxy

Proxy everything to `http://<host>:8470`. The API is under `/api`; everything else is the single-page app, which falls back to `index.html` for client-side routes. Example (Caddy):

```
tickets.example.com {
    reverse_proxy localhost:8470
}
```

## Backups

Back up the data directory: `oneticket.db` (SQLite in WAL mode, so include the `-wal` / `-shm` files or stop the container first) and **`secret.key`** if you don't set `SECRET_KEY`. Without the key, saved secrets can't be decrypted and have to be re-entered.

## Upgrading

Database migrations run automatically at startup and can't be undone, so back up first.

1. Back up the database:

   ```sh
   docker run --rm -v "$PWD/data":/data alpine sh -c \
     'apk add -q sqlite && sqlite3 /data/oneticket.db ".backup /data/backup-$(date +%F).db"'
   ```

2. Run `docker compose pull && docker compose up -d`.

### Automatic updates

With `COMPOSE_FILE=compose.yml:compose.autoupdate.yml` and `ONETICKET_DIR` set in `.env`, a second container, `oneticket-updater` (`docker:cli`, running `deploy/autoupdate.sh`), keeps OneTicket on the newest image of `ONETICKET_TAG`. Every `ONETICKET_UPDATE_INTERVAL` seconds it pulls the image. When the image changed, it:

1. backs up `oneticket.db` to `data/backups/oneticket-<time>-before-<version>.db`, keeping the newest `ONETICKET_KEEP_BACKUPS`;
2. recreates the `oneticket` container only.

If the backup fails, it doesn't update. It needs the Docker socket and mounts `ONETICKET_DIR` at the same path, so relative paths in `.env` mean the same inside it. Follow it with `docker logs -f oneticket-updater`.

With `ONETICKET_TAG=latest` only releases are deployed, never unreleased `main`.

If startup fails with `migration N was previously applied but is missing in the resolved migrations`, the database was migrated by a newer build than the one you're running, for example a test branch. Deploy a build that includes migration N, or restore the backup.

### Upgrading past migration 12 (email trust)

Emails must now be unique. The migration clears duplicates, keeping the email on the user with a linked SSO identity, or else the oldest user. Existing emails count as set by an administrator, so they can be used for SSO adoption. Before relying on adoption, check the emails of local accounts that have no SSO identity. See [Authentication](05-authentication.md#email-adoption-trade-off).
