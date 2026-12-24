# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Multi-stage build for the Aurora web shell:
#   1. `builder`: Rust 1.90 (workspace MSRV) + Node 22 build the backend binary and the Svelte UI.
#   2. `runtime`: slim Debian with the binary, the built UI, FFmpeg (optional seek-bar thumbnails
#      and duration probing), Python 3 and aria2 (the direct-download gateway behind /api/direct).
#
# Build from the repository root:
#   docker build -f deploy/Dockerfile -t aurora-web:local .

FROM rust:1.90-bookworm AS builder
WORKDIR /src

# Node 22 for the UI build (the Vite toolchain requires >= 22).
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl ca-certificates \
    && curl -fsSL https://deb.nodesource.com/setup_22.x | bash - \
    && apt-get install -y --no-install-recommends nodejs \
    && rm -rf /var/lib/apt/lists/*

# The UI's lockfile first, so `npm ci` is cached until package files change.
COPY ui/package.json ui/package-lock.json ./ui/
RUN cd ui && npm ci --no-audit --no-fund

# The workspace manifests first, to cache the dependency build; the source is copied after.
COPY Cargo.toml Cargo.lock rust-toolchain.toml THIRD_PARTY_NOTICES.md ./
COPY crates ./crates
COPY vendor ./vendor
COPY src-tauri ./src-tauri
COPY ui ./ui

# ts-rs writes the bindings to ui/src/lib/bindings during tests; the build only needs the binary.
# No `--locked`: the web shell's dependency list differs from the desktop lockfile (Tauri and
# rfd removed, axum added), so Cargo updates the lockfile once inside the image build.
RUN cargo build --release -p torrentplayer-app \
    && cd ui && npm run build

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends aria2 ca-certificates ffmpeg python3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data --shell /usr/sbin/nologin torrentplayer \
    && mkdir -p /data \
    && chown -R torrentplayer:torrentplayer /data

COPY --from=builder /src/target/release/torrentplayer /usr/local/bin/torrentplayer
COPY --from=builder /src/ui/dist /opt/torrentplayer/ui
COPY deploy/gateway.py /opt/torrentplayer/gateway.py
COPY deploy/entrypoint-web.sh /opt/torrentplayer/entrypoint-web.sh
COPY deploy/mcp_server.py /opt/torrentplayer/mcp_server.py
RUN chmod 755 /opt/torrentplayer/gateway.py /opt/torrentplayer/entrypoint-web.sh /opt/torrentplayer/mcp_server.py

ENV TORRENTPLAYER_PROFILE_DIR=/data \
    TORRENTPLAYER_WEB_DIR=/opt/torrentplayer/ui \
    TORRENTPLAYER_WEB_ADDR=127.0.0.1:8788 \
    TORRENTPLAYER_GATEWAY_ADDR=0.0.0.0:8787 \
    DIRECT_DOWNLOAD_DIR=/data/direct \
    AURORA_ALLOWED_DOWNLOAD_DIRS= \
    AURORA_HTTPS_ADDR= \
    AURORA_HTTPS_CERT= \
    AURORA_HTTPS_KEY= \
    AURORA_API_TOKEN= \
    HOME=/data

EXPOSE 8787
VOLUME ["/data"]
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD python3 -c "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8787/healthz', timeout=3).read()"
USER torrentplayer
ENTRYPOINT ["/opt/torrentplayer/entrypoint-web.sh"]
