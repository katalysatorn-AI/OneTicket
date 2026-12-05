# --- Frontend build ---
FROM node:22-alpine AS frontend
WORKDIR /app
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY frontend/ ./
RUN npm run build

# --- Backend build ---
# Not -slim: building the bundled OpenSSL (for SQLCipher) needs make and perl.
FROM rust:1-bookworm AS backend
WORKDIR /app
# Cache dependencies separately from source.
COPY backend/Cargo.toml backend/Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --release && rm -rf src
COPY backend/ ./
RUN touch src/main.rs && cargo build --release

# --- Runtime ---
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home /app oneticket \
    && mkdir -p /data && chown oneticket /data
WORKDIR /app
COPY --from=backend /app/target/release/oneticket /app/oneticket
COPY --from=frontend /app/dist /app/static
USER oneticket
ENV PORT=8470 PORTAL_PORT=8480 DB_PATH=/data/oneticket.db STATIC_DIR=/app/static
# 8470: the app; 8480: the service portal.
EXPOSE 8470 8480
HEALTHCHECK --interval=30s --timeout=3s CMD curl -fsS http://localhost:${PORT}/api/health || exit 1
CMD ["/app/oneticket"]
