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
| `1` | The newest 1.x release: no breaking changes, a safe pin |
| `1.0`, `1.0.0` | A release line or one exact release |
| `edge`, `sha-<short>` | `main`, unreleased |

Releases are git tags `vX.Y.Z`; pushing one publishes `X.Y.Z`, `X.Y`, `X` and `latest`. Releases follow [SemVer](https://semver.org): from 1.0.0, the API, configuration and data model stay compatible within a major version, and breaking changes need a new one.

## Compose files

`compose.yml` runs the published image. Add extra files with `COMPOSE_FILE` in `.env` (separated by `:`):

- **`compose.autoupdate.yml`**: updates OneTicket by itself. See [Automatic updates](#automatic-updates).
- **`compose.build.yml`**: builds the image from the checkout instead of pulling it, for development. It also renames the container (`ONETICKET_CONTAINER`, default `oneticket-dev`), so a development instance never replaces production.

## Configuration (`.env`)

| Variable | Default | Purpose |
| --- | --- | --- |
| `ONETICKET_PORT` | `8470` | Host port the app is published on |
| `ONETICKET_PORTAL_PORT` | `8480` | Host port the [service portal](04-service-portal.md) is published on |
| `PORTAL_PORT` | `8480` | The portal's port inside the container; `off` turns the portal off |
| `PORTAL_PUBLIC_URL` | – | The portal's public address, e.g. `https://help.example.com`, for its OIDC callback; else taken from `X-Forwarded-Proto`/`Host` |
| `ONETICKET_DATA_DIR` | `./data` | Host directory holding `oneticket.db`; must be writable by UID 10001 |
| `PUBLIC_URL` | – | Public address users reach OneTicket on. Used for the OIDC callback URL, links in emails and webhook URLs. If empty, it is taken from `X-Forwarded-Proto` / `X-Forwarded-Host` |
| `ADMIN_USERNAME` / `ADMIN_PASSWORD` | – | Initial admin, first start only |
| `COOKIE_SECURE` | `true` | Keep `true` behind HTTPS; `false` only for plain-HTTP local testing, otherwise the browser won't send the session cookie |
| `SESSION_DAYS` | `30` | Login session lifetime |
| `ONETICKET_TITLE` | – | This instance's title, shown in the browser tab and the top-left, e.g. `OneTicket (non-prod)`. Overrides the title in *Settings › Personalisation* and locks it there, so an environment keeps its own title even if its database is copied from another |
| `SECRET_KEY` | generated | Base64 of 32 random bytes (`openssl rand -base64 32`) that encrypts stored secrets: the SMTP password and the OIDC provider settings. If unset, one is generated into `secret.key` in the data dir |
| `ENCRYPT_DATA` | – | Encryption of the whole database. Unset: new installs are encrypted, and an admin of an existing unencrypted one is asked on sign-in. `true`: encrypt an existing database on the next start. `false`: don't encrypt (**not supported**). See [Encryption at rest](#encryption-at-rest) |
| `DATA_KEY` | generated | Base64 of 32 random bytes: the database key, separate from `SECRET_KEY`. If unset, one is generated into `data.key` in the data dir |
| `OLD_DATA_KEY` | – | Rotating `DATA_KEY`: the old key here, the new one in `DATA_KEY`. Start once, then remove it |
| `OLD_SECRET_KEY` | – | Rotating `SECRET_KEY`: the old key here, the new one in `SECRET_KEY`. Stored secrets are re-encrypted on start. Remove it afterwards |
| `RUST_LOG` | `info` | Log level |
| `ONETICKET_TAG` | `latest` | Image tag to run, see [Image tags](#image-tags) |
| `COMPOSE_FILE` | `compose.yml` | Extra compose files, see [Compose files](#compose-files) |
| `ONETICKET_DIR` | – | `compose.autoupdate.yml` only, required: absolute path of the directory holding `compose.yml` and `.env` |
| `ONETICKET_UPDATE_INTERVAL` | `300` | `compose.autoupdate.yml` only: seconds between checks for a new image |
| `ONETICKET_KEEP_BACKUPS` | `10` | `compose.autoupdate.yml` only: pre-update database backups to keep |
| `ONETICKET_CONTAINER` | `oneticket-dev` | `compose.build.yml` only: container name |

Inside the container `PORT`, `DB_PATH` and `STATIC_DIR` are set by the Dockerfile and `compose.yml`; you don't normally change them.

## Reverse proxy

Proxy the app's site to `http://<host>:8470` and the [service portal](04-service-portal.md)'s site to `http://<host>:8480`. The API is under `/api`; everything else is the single-page app, which falls back to `index.html` (on the portal: `portal.html`) for client-side routes. Example (Caddy):

```
tickets.example.com {
    reverse_proxy localhost:8470
}
help.example.com {
    reverse_proxy localhost:8480
}
```

## Encryption at rest

**Only encrypted installs are supported.** OneTicket uses SQLCipher to encrypt the whole database: tickets, notes, uploaded images, the logo, settings and history. Backups made from it are encrypted too.

- **New installs** start encrypted, unless `ENCRYPT_DATA=false`.
- **Existing unencrypted installs** (from before 0.18.0): when an admin signs in, they are asked *Encrypt this OneTicket?*
  - **Encrypt now** restarts OneTicket, which encrypts the database before anything else opens it. The page reloads by itself after a few seconds. The original is replaced only after the encrypted copy has been checked.
  - **Not now** asks again at the next sign-in. **Don't ask again** stops the prompt.
  - Or set `ENCRYPT_DATA=true` and restart.
- **There is no way back** to an unencrypted database from the app.

### Keys

There are two separate keys:

| Key | Set with | Or generated into | Protects |
|---|---|---|---|
| Database key | `DATA_KEY` | `data.key` | the whole database file and its backups |
| Secrets key | `SECRET_KEY` | `secret.key` | the SMTP password and the OIDC provider settings (issuer URL, client ID and secret, scopes, groups claim, options), sealed inside the database |

**If you lose the database key, the data is unrecoverable.** Nobody can open the database or any backup made from it.

A generated `data.key` sits next to the database. Then anyone who copies the whole data directory has both the database and its key. To protect against that, move the key out of the data directory:

1. Copy the value of `data.key` into `DATA_KEY` in `.env` (and `secret.key` into `SECRET_KEY`).
2. Keep a copy of both somewhere safe, away from the server.
3. Restart, check OneTicket starts, then delete `data.key` and `secret.key`.

An encrypted database started without its key, or with the wrong one, doesn't start. It stops with `is DATA_KEY / data.key the key it was encrypted with?` rather than starting empty.

### Rotating a key

1. Generate a new key: `openssl rand -base64 32`.
2. Put the new key in `DATA_KEY` and the old one in `OLD_DATA_KEY` (or `SECRET_KEY` / `OLD_SECRET_KEY` for the secrets key).
3. Restart once. The log says `re-encrypted the database with the new DATA_KEY`.
4. Remove `OLD_DATA_KEY` (or `OLD_SECRET_KEY`).

Backups made before the rotation still need the old key: keep it as long as you keep them.

### What is not encrypted

- `data.key`, `secret.key` and `.env`, which hold the keys.
- Backups made before the database was encrypted.
- Container logs (usernames, ticket IDs, errors; no ticket text).
- Traffic: OneTicket serves plain HTTP, so put HTTPS in front of it (see [Reverse proxy](#reverse-proxy)).
- Emails sent to contacts.

## Backups

Back up the data directory: `oneticket.db` (in WAL mode, so include the `-wal` / `-shm` files or stop the container first), plus the keys if you don't set them in `.env`: **`data.key`** (without it the database can't be opened at all) and **`secret.key`** (without it the SMTP password and OIDC providers have to be entered again). Keep the keys apart from the database backups.

An encrypted database can't be copied with `sqlite3 .backup`. Stop the container and copy the files instead.

## Restoring a backup

Practise this before you need it: a backup you haven't restored is only a hope.

### Check a backup (restore drill)

From a checkout of the repository, on the server:

```sh
scripts/restore-check.sh data/backups/oneticket-<time>-before-<version>.db data
```

The second argument is the directory with `data.key` and `secret.key`. Leave it out if they are next to the backup, or set `DATA_KEY` / `SECRET_KEY` in the environment instead. A third argument picks the image (default `ghcr.io/katalysatorn/oneticket:latest`).

The script:

1. copies the backup (and its `-wal` file) and the keys into a scratch directory. The originals are mounted read-only and never changed;
2. runs `oneticket verify` on the copy. It opens the copy with the keys, applies any newer migrations, runs SQLite's integrity check, and checks that the SMTP password and OIDC provider settings decrypt. It also prints row counts: tickets, notes, history entries, images, contacts, Configuration Items, users, groups and OIDC providers;
3. starts the copy as a throwaway container, `oneticket-restore` on port `RESTORE_PORT` (default 8472), and waits for `/api/health`;
4. removes the container and the copy. With `KEEP=1` the container keeps running so you can sign in and look around; remove it afterwards with `docker rm -f oneticket-restore`.

It ends with `OK` and `health ok`, or exits non-zero with the reason, for example:

- `is encrypted, but there is no DATA_KEY and no /data/data.key`: the database key is missing;
- `the SMTP password doesn't open with SECRET_KEY / secret.key`: the secrets key is missing or wrong.

Compare the counts with the live instance. A backup made before an upgrade holds the data as it was then.

### Restore for real

1. Run the drill on the backup you are going to restore (above).
2. Stop OneTicket: `docker compose stop oneticket`, plus the updater if you use it.
3. Move the current `oneticket.db`, `oneticket.db-wal` and `oneticket.db-shm` aside. Don't delete them yet.
4. Copy the backup to `data/oneticket.db`, and its `-wal` file to `data/oneticket.db-wal` if there is one. Make both owned by UID 10001.
5. Make sure the keys the backup needs are in place: `data.key` / `DATA_KEY`, `secret.key` / `SECRET_KEY`.
6. Start it again: `docker compose up -d`. Check `docker compose logs oneticket` for `database ready`.

`oneticket verify` can be run by hand on any copy: `docker run --rm -e DB_PATH=/data/oneticket.db -v <dir>:/data <image> /app/oneticket verify`. Run it on a copy only, never on the live database, because it migrates the database.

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

1. backs up `oneticket.db` to `data/backups/oneticket-<time>-before-<version>.db`, keeping the newest `ONETICKET_KEEP_BACKUPS`. An unencrypted database is copied with `sqlite3 .backup`. An encrypted one is copied with OneTicket stopped (it is about to be replaced anyway), with its `-wal` file, and the backup stays encrypted;
2. recreates the `oneticket` container only.

If the backup fails, it doesn't update. It needs the Docker socket and mounts `ONETICKET_DIR` at the same path, so relative paths in `.env` mean the same inside it. Follow it with `docker logs -f oneticket-updater`.

With `ONETICKET_TAG=latest` only releases are deployed, never unreleased `main`.

If startup fails with `migration N was previously applied but is missing in the resolved migrations`, the database was migrated by a newer build than the one you're running, for example a test branch. Deploy a build that includes migration N, or restore the backup.

### Upgrading past migration 12 (email trust)

Emails must now be unique. The migration clears duplicates, keeping the email on the user with a linked SSO identity, or else the oldest user. Existing emails count as set by an administrator, so they can be used for SSO adoption. Before relying on adoption, check the emails of local accounts that have no SSO identity. See [Authentication](08-authentication.md#email-adoption-trade-off).
