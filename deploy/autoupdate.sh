#!/bin/sh
# Auto-update loop for compose.autoupdate.yml. Every $INTERVAL seconds:
# pull $IMAGE; if it differs from what the oneticket container runs, back up
# the database (migrations run on start and can't be undone), then redeploy.
# Backups go to <data dir>/backups/, keeping the newest $KEEP_BACKUPS.
set -u
cd "$ONETICKET_DIR" || exit 1
apk add -q --no-cache sqlite >/dev/null || echo "autoupdate: sqlite3 unavailable, backups will fail"

case "$ONETICKET_DATA_DIR" in
  /*) data="$ONETICKET_DATA_DIR" ;;
  *) data="$ONETICKET_DIR/${ONETICKET_DATA_DIR#./}" ;;
esac

log() { echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) autoupdate: $*"; }

log "watching $IMAGE every ${INTERVAL}s (data in $data)"
while :; do
  if docker pull -q "$IMAGE" >/dev/null; then
    new=$(docker image inspect -f '{{.Id}}' "$IMAGE" 2>/dev/null)
    running=$(docker inspect -f '{{.Image}}' "${CONTAINER:-oneticket}" 2>/dev/null || true)
    if [ -n "$new" ] && [ "$new" != "$running" ]; then
      version=$(docker image inspect -f '{{index .Config.Labels "org.opencontainers.image.version"}}' "$IMAGE" 2>/dev/null)
      log "new image ${version:-$new}"
      ok=1
      if [ -f "$data/oneticket.db" ]; then
        mkdir -p "$data/backups"
        backup="$data/backups/oneticket-$(date -u +%Y%m%dT%H%M%SZ)-before-${version:-update}.db"
        if [ "$(head -c 15 "$data/oneticket.db")" = "SQLite format 3" ]; then
          sqlite3 "$data/oneticket.db" ".backup '$backup'"
        else
          # Encrypted (ENCRYPT_DATA): sqlite3 can't read it, so stop OneTicket
          # (it is about to be replaced anyway) and copy the file, with its
          # write-ahead log. The backup stays encrypted with SECRET_KEY.
          docker stop "${CONTAINER:-oneticket}" >/dev/null &&
            cp "$data/oneticket.db" "$backup" &&
            { [ ! -s "$data/oneticket.db-wal" ] || cp "$data/oneticket.db-wal" "$backup-wal"; }
        fi
        if [ $? -eq 0 ]; then
          chown 10001 "$backup" "$data/backups" 2>/dev/null
          log "backed up the database to $backup"
          ls -1t "$data/backups"/oneticket-*.db 2>/dev/null | tail -n +"$((KEEP_BACKUPS + 1))" |
            while read -r old; do rm -f "$old" "$old-wal"; done
        else
          ok=0
          log "backup failed: not updating"
        fi
      fi
      if [ "$ok" = 1 ]; then
        docker compose up -d --no-deps oneticket && log "redeployed"
      fi
    fi
  else
    log "pull failed; will retry"
  fi
  sleep "$INTERVAL"
done
