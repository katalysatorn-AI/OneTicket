# OneTicket

[![Caveman](https://img.shields.io/badge/written_with-caveman-orange?style=flat-square)](https://github.com/JuliusBrussee/caveman)

A simple, self-hosted ticketing system built around **cascading tickets**.
There is one ticket type: any ticket can have a parent and any number of
children, to any depth, and resolving can cascade up and down the chain.

- Cascading tickets with per-ticket resolve rules
- Contacts (the affected person) who get public notes by email
- A service portal where people raise requests from forms and follow their
  own tickets
- SLAs: response and resolution targets, due dates and warnings
- Markdown notes and descriptions with pasted images
- Fuzzy search over everything, with inline filters
- Local accounts and single sign-on through any OIDC provider (PocketID,
  Authentik, Keycloak, Entra ID…), with group mapping
- Health checks and webhooks (Pangolin, Uptime Kuma) that open and resolve
  tickets by themselves

It runs as one Docker container (Rust backend, Vue frontend, SQLite) on two
ports, the app and the service portal, meant to sit behind a reverse proxy.

## Quick start

OneTicket is published as a Docker image, `ghcr.io/katalysatorn-ai/oneticket`.
You only need `compose.yml` and `.env.example` from this repository:

```sh
git clone <this repository> oneticket && cd oneticket
cp .env.example .env                      # set ADMIN_PASSWORD at least
mkdir -p data && sudo chown 10001 data    # the container runs as UID 10001
docker compose up -d
```

Open `http://localhost:8470` and sign in with the admin from `.env`. The
admin is only created when the database is empty; you can remove
`ADMIN_PASSWORD` from `.env` afterwards. To try it over plain HTTP, set
`COOKIE_SECURE=false`.

`ONETICKET_TAG` in `.env` picks the version: `latest` (the newest release,
the default), a release such as `1`, `1.0` or `1.0.0`, or `edge`
(unreleased `main`). Releases follow [SemVer](https://semver.org): within
1.x the API, configuration and data stay compatible, so `1` is a safe
pin. To build from source instead, set
`COMPOSE_FILE=compose.yml:compose.build.yml`.

## Configuration

Set these in `.env`:

| Variable | Default | Purpose |
| --- | --- | --- |
| `ONETICKET_PORT` | `8470` | Host port the app is published on |
| `ONETICKET_PORTAL_PORT` | `8480` | Host port the service portal is published on |
| `PORTAL_PORT` | `8480` | `off` turns the service portal off |
| `PORTAL_PUBLIC_URL` | – | Address users reach the portal on, e.g. `https://help.example.com`. Needed for SSO on the portal |
| `ONETICKET_DATA_DIR` | `./data` | Host directory for the database; writable by UID 10001 |
| `PUBLIC_URL` | – | Address users reach OneTicket on, e.g. `https://tickets.example.com`. Needed for SSO, links in emails and webhook URLs |
| `ADMIN_USERNAME` / `ADMIN_PASSWORD` | – | Initial admin, first start only |
| `COOKIE_SECURE` | `true` | Keep `true` behind HTTPS; `false` only for plain-HTTP testing |
| `SESSION_DAYS` | `30` | How long a sign-in lasts |
| `ONETICKET_TITLE` | – | This instance's title (browser tab and top-left), e.g. `OneTicket (non-prod)`. Overrides **Settings → Personalisation** |
| `SECRET_KEY` | generated | Base64 32-byte key (`openssl rand -base64 32`) that encrypts stored secrets (the SMTP password and the OIDC provider settings). If unset, one is generated into `secret.key` in the data directory |
| `ENCRYPT_DATA` | – | Encryption of the whole database (tickets, notes, images, settings). Unset: new installs are encrypted, and an admin of an existing unencrypted one is asked on sign-in. `true`: encrypt an existing database on the next start. `false`: don't encrypt (**not supported**, see below). **Lose the key and the data is gone** |
| `DATA_KEY` | generated | Base64 32-byte key for the encrypted database, separate from `SECRET_KEY`. If unset, one is generated into `data.key` in the data directory |
| `OLD_DATA_KEY` | – | To rotate the database key: the old key here, the new one in `DATA_KEY`; start once, then remove it |
| `OLD_SECRET_KEY` | – | To rotate `SECRET_KEY`: the old key here, the new one in `SECRET_KEY`; stored secrets are re-encrypted on start. Remove it afterwards |
| `RUST_LOG` | `info` | Log level |

Everything else (SMTP, SSO providers, groups, health checks) is set up in
the app under **Settings**.

### Encryption

Only encrypted installs are supported. New installs are encrypted by
default. On an existing unencrypted install, an admin is asked on sign-in
to encrypt it: do so. `ENCRYPT_DATA=false` still starts OneTicket
unencrypted, but such installs are unsupported.

## Reverse proxy

Send the app's site to port 8470 and the service portal's to 8480. Example
(Caddy):

```
tickets.example.com {
    reverse_proxy localhost:8470
}
help.example.com {
    reverse_proxy localhost:8480
}
```

For SSO on the portal, add its callback
(`https://help.example.com/api/auth/oidc/<slug>/callback`) at the provider
as well.

## Backups and upgrades

Back up the data directory: `oneticket.db` and, unless you set
`SECRET_KEY`, `secret.key`. Without the key, stored secrets such as the
SMTP password can't be decrypted and have to be entered again. If the
database is encrypted, also keep `data.key` (or `DATA_KEY`): without it the
database and its backups can't be read at all. Keep a copy somewhere other
than the data directory, or anyone with the directory has both.

To check that a backup can be restored, run
`scripts/restore-check.sh <backup.db> [key dir]`: it restores a copy into
a throwaway container, checks it and removes it again. See the docs.

To upgrade, run `docker compose pull && docker compose up -d`. Database
migrations run automatically on start and can't be undone, so back up first.

When a new version has database migrations, OneTicket backs up the
database to `data/backups/` on start before running them (`BACKUP_KEEP`,
default 10). To upgrade automatically, use an updater that follows the
container's `autoupdate.enable=true` label.

## Documentation

The full documentation (tickets and resolve rules, search syntax, SSO
setup, health checks and webhooks, the API reference and developer notes)
is in the `oneticket` project of the docs hub.

## License

OneTicket is source-available under the [Katalysatorn Noncommercial License 1.0.0](LICENSE.md).

- **Free:** personal use, hobby projects, study and research, and use by charities, schools and other educational institutions, and public research organizations.
- **Needs a paid license:** any commercial use, including use by or for a business, and any use by government bodies or agencies.

For commercial or government licensing, email me@katalysatorn.xyz.
