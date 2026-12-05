#!/bin/sh
# Runs the tests: backend unit tests, frontend unit tests and the frontend
# build. Quiet: prints one line per step, and the details only of what
# fails. Exits non-zero if anything fails.
#
# Uses cargo / npm when they are installed, otherwise Docker
# (rust:1-slim-bookworm, node:22-alpine), with named volumes caching the
# Rust registry and build. Also run by the pre-push hook (.githooks) and,
# step for step, by .github/workflows/tests.yml.
#
#   scripts/check.sh            all steps
#   scripts/check.sh backend    only the backend
#   scripts/check.sh frontend   only the frontend
set -u
cd "$(dirname "$0")/.."
root=$PWD
what=${1:-all}
log=$(mktemp)
trap 'rm -f "$log"' EXIT
failed=0

step() { # name, command...
  name=$1
  shift
  if "$@" >"$log" 2>&1; then
    echo "ok    $name"
  else
    echo "FAIL  $name"
    # The useful part only: failing tests, panics, errors and the summary.
    grep -E 'FAILED|panicked|^error|^---- |test result|FAIL|AssertionError|Error:|✗|×|expected|received|^  left|^ right|assertion' "$log" | head -60
    failed=1
  fi
}

backend() {
  if command -v cargo >/dev/null 2>&1 && cc --version >/dev/null 2>&1; then
    (cd backend && cargo test --locked --quiet)
  else
    docker run --rm -v "$root/backend":/src -v ot-cargo-registry:/usr/local/cargo/registry \
      -v ot-cargo-target:/target -e CARGO_TARGET_DIR=/target -w /src rust:1-slim-bookworm \
      cargo test --locked --quiet
  fi
}

frontend() {
  if command -v npm >/dev/null 2>&1; then
    (cd frontend && npm ci --silent && npm test --silent && npx vite build --outDir "$(mktemp -d)" --emptyOutDir)
  else
    docker run --rm -u "$(id -u):$(id -g)" -e HOME=/tmp -v "$root/frontend":/app -w /app node:22-alpine \
      sh -c 'npm ci --silent && npm test --silent && npx vite build --outDir /tmp/dist --emptyOutDir; s=$?; rm -rf node_modules; exit $s'
  fi
}

[ "$what" = frontend ] || step "backend: cargo test" backend
[ "$what" = backend ] || step "frontend: tests and build" frontend
exit $failed
