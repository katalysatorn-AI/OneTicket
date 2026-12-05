# Installation and configuration

OneTicket ships as one Docker image (multi-stage `Dockerfile`) that serves the API under `/api` and the built single-page app for everything else, on port `8470`.

## Run with Docker Compose

```sh
cp .env.example .env                      # edit ADMIN_PASSWORD, ports, data dir
mkdir -p data && sudo chown 10001 data    # the container runs as UID 10001
docker compose up -d --build
```

Open `http://localhost:8470` (or whatever `ONETICKET_PORT` is) and sign in with the admin from `.env`. The admin is only created when the database has no users; remove `ADMIN_PASSWORD` from `.env` after the first start.

`GET /api/health` returns `ok` once the app is up.

## Configuration (`.env`)

| Variable | Default | Purpose |
| --- | --- | --- |
| `ONETICKET_PORT` | `8470` | Host port the app is published on |
| `ONETICKET_DATA_DIR` | `./data` | Host directory holding `oneticket.db`; must be writable by UID 10001 |
| `PUBLIC_URL` | – | Public address users reach OneTicket on. Used for the OIDC callback URL, links in emails and webhook URLs. If empty, it is taken from `X-Forwarded-Proto` / `X-Forwarded-Host` |
| `ADMIN_USERNAME` / `ADMIN_PASSWORD` | – | Initial admin, first start only |
| `COOKIE_SECURE` | `true` | Keep `true` behind HTTPS; `false` only for plain-HTTP local testing, otherwise the browser won't send the session cookie |
| `SESSION_DAYS` | `30` | Login session lifetime |
| `SECRET_KEY` | generated | Base64 of 32 random bytes (`openssl rand -base64 32`) that encrypts stored secrets such as the SMTP password. If unset, one is generated into `secret.key` in the data dir |
| `RUST_LOG` | `info` | Log level |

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

1. Back up the database. Migrations can't be undone:

   ```sh
   docker run --rm -v "$PWD/data":/data alpine sh -c \
     'apk add -q sqlite && sqlite3 /data/oneticket.db ".backup /data/backup-$(date +%F).db"'
   ```

2. Pull the new code and run `docker compose up -d --build`. Database migrations run automatically at startup.

If startup fails with `migration N was previously applied but is missing in the resolved migrations`, the database was migrated by a newer build than the one you're running, for example a test branch. Deploy a build that includes migration N, or restore the backup.

### Upgrading past migration 12 (email trust)

Emails must now be unique. The migration clears duplicates, keeping the email on the user with a linked SSO identity, or else the oldest user. Existing emails count as set by an administrator, so they can be used for SSO adoption. Before relying on adoption, check the emails of local accounts that have no SSO identity. See [Authentication](05-authentication.md#email-adoption-trade-off).
