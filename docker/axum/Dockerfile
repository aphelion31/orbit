# syntax=docker/dockerfile:1
# Multi-stage production build for Orbit Axum server (Pulsar CS Desk + Saturn Backlog)

FROM oven/bun:1.4.4-slim AS web-builder
WORKDIR /app/web/apps/pulsar
COPY web/apps/pulsar/package.json web/apps/pulsar/bun.lock ./
RUN --mount=type=cache,target=/root/.bun/install/cache bun install --frozen-lockfile
COPY web/apps/pulsar .
RUN bun run typecheck && bun run build

FROM oven/bun:1.4.4-slim AS venus-web-builder
WORKDIR /app/web/apps/venus
COPY web/apps/venus/package.json web/apps/venus/bun.lock ./
RUN --mount=type=cache,target=/root/.bun/install/cache bun install --frozen-lockfile
COPY web/apps/venus .
RUN bun run typecheck && bun run build

FROM oven/bun:1.4.4-slim AS klyro-web-builder
WORKDIR /app/web/tools/klyro
COPY web/tools/klyro/package.json web/tools/klyro/bun.lock ./
RUN --mount=type=cache,target=/root/.bun/install/cache bun install --frozen-lockfile
COPY web/tools/klyro .
RUN bun run typecheck && bun run build

FROM rust:1.100.1-bookworm AS builder
RUN apt-get update && apt-get install -y --no-install-recommends \
    cmake make g++ pkg-config \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
ARG CARGO_BUILD_JOBS
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY web/tools/*.svg web/tools/
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=orbit-cargo-registry \
    --mount=type=cache,target=/usr/local/cargo/git,id=orbit-cargo-git \
    --mount=type=cache,target=/app/target,id=orbit-cargo-target \
    sh -c 'if [ -n "$CARGO_BUILD_JOBS" ]; then \
      CARGO_BUILD_JOBS="$CARGO_BUILD_JOBS" cargo build --release --locked --bin orbit; \
    else \
      cargo build --release --locked --bin orbit; \
    fi && cp /app/target/release/orbit /usr/local/bin/orbit-built'

# Only the program, for `docker build --target binary --output`.
FROM scratch AS binary
COPY --from=builder /usr/local/bin/orbit-built /orbit

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 1001 circleit \
    && useradd --uid 1001 --gid circleit --create-home circleit

WORKDIR /srv/orbit
COPY --from=builder /usr/local/bin/orbit-built /usr/local/bin/orbit
COPY --chown=circleit:circleit --from=web-builder /app/web/apps/pulsar/build/client /srv/orbit/web/apps/pulsar/build/client
COPY --chown=circleit:circleit --from=venus-web-builder /app/web/apps/venus/build/client /srv/orbit/web/apps/venus/build/client
COPY --chown=circleit:circleit --from=klyro-web-builder /app/web/tools/klyro/build/client /srv/orbit/web/tools/klyro/build/client
COPY --chown=circleit:circleit web/apps/saturn /srv/orbit/web/apps/saturn
RUN chown circleit:circleit /srv/orbit \
    && install -d -o circleit -g circleit -m 750 /data/storage/pulsar /data/storage/saturn

USER circleit
ENV HOME=/home/circleit \
    BIND=0.0.0.0:3000 \
    PULSAR_WEB_DIR=/srv/orbit/web/apps/pulsar/build/client \
    SATURN_WEB_DIR=/srv/orbit/web/apps/saturn \
    VENUS_WEB_DIR=/srv/orbit/web/apps/venus/build/client \
    KLYRO_WEB_DIR=/srv/orbit/web/tools/klyro/build/client \
    PULSAR_STORAGE_DIR=/data/storage/pulsar \
    SATURN_STORAGE_DIR=/data/storage/saturn \
    RUST_LOG=info,tower_http=warn

EXPOSE 3000
HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -sf http://127.0.0.1:3000/ready >/dev/null || exit 1

ENTRYPOINT ["/usr/local/bin/orbit"]
