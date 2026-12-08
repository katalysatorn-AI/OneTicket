#!/bin/sh
# Restore drill: checks that a backup can be restored, without touching the
# running OneTicket or the backup itself.
#
#   scripts/restore-check.sh <backup.db> [key dir] [image]
#
# Copies the backup (and its -wal file, if any) into a scratch directory,
# with data.key and secret.key from <key dir> if they are there. DATA_KEY,
# SECRET_KEY and OLD_SECRET_KEY are passed through from the environment.
# Then, with <image> (default ghcr.io/katalysatorn-ai/oneticket:latest):
#
#   1. `oneticket verify`: opens the copy with the keys, migrates it, runs
#      SQLite's integrity check, opens the sealed secrets and prints row
#      counts to compare with the source;
#   2. starts the copy as a throwaway container (oneticket-restore, port
#      RESTORE_PORT, default 8472) and waits for /api/health.
#
# The scratch copy and container are removed at the end; set KEEP=1 to keep
# the container running to look around (remove it with
# `docker rm -f oneticket-restore`).
set -eu

backup=${1:?usage: restore-check.sh <backup.db> [key dir] [image]}
keys=${2:-$(dirname "$backup")}
image=${3:-ghcr.io/katalysatorn-ai/oneticket:latest}
port=${RESTORE_PORT:-8472}
name=oneticket-restore

[ -f "$backup" ] || { echo "no such backup: $backup" >&2; exit 1; }
scratch=$(mktemp -d "${TMPDIR:-/tmp}/oneticket-restore.XXXXXX")
cleanup() {
  [ "${KEEP:-0}" = 1 ] || docker rm -f "$name" >/dev/null 2>&1 || true
  # The copy belongs to the container's user (10001): remove it through Docker.
  [ "${KEEP:-0}" = 1 ] || docker run --rm -v "$scratch:/s" alpine sh -c 'rm -rf /s/* /s/.[!.]*' >/dev/null 2>&1 || true
  [ "${KEEP:-0}" = 1 ] || rmdir "$scratch" 2>/dev/null || true
}
trap cleanup EXIT

# Copied through Docker: backups and keys belong to the container's user
# (10001) and secret.key is readable by it only. Both are mounted read-only.
bdir=$(cd "$(dirname "$backup")" && pwd)
kdir=$(cd "$keys" && pwd)
docker run --rm -v "$bdir:/b:ro" -v "$kdir:/k:ro" -v "$scratch:/s" -e B="$(basename "$backup")" alpine sh -c '
  cp "/b/$B" /s/oneticket.db
  [ ! -s "/b/$B-wal" ] || cp "/b/$B-wal" /s/oneticket.db-wal
  for k in data.key secret.key; do [ ! -f "/k/$k" ] || cp "/k/$k" "/s/$k"; done
  chown -R 10001 /s && ls /s'

# The copy, its keys and the key variables, for `docker run`.
set -- -e DB_PATH=/data/oneticket.db -e COOKIE_SECURE=false \
  -e DATA_KEY -e SECRET_KEY -e OLD_SECRET_KEY -v "$scratch:/data"

echo "== verify $backup"
docker run --rm "$@" "$image" /app/oneticket verify

echo "== start on port $port"
docker rm -f "$name" >/dev/null 2>&1 || true
docker run -d --name "$name" -p "$port:8470" "$@" "$image" >/dev/null
for _ in $(seq 30); do
  if [ "$(curl -fsS "http://localhost:$port/api/health" 2>/dev/null)" = ok ]; then
    echo "health ok: http://localhost:$port"
    [ "${KEEP:-0}" = 1 ] && echo "kept running as $name, with the copy in $scratch"
    exit 0
  fi
  sleep 1
done
echo "did not become healthy:" >&2
docker logs --tail 20 "$name" >&2
exit 1
