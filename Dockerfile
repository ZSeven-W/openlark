# Multi-stage build for pure-Rust OpenLark Server + CLI (embedded SQLite WAL).
#
# The headless server/CLI do not need the sibling `jian` UI repo: the UI crates
# are dropped from the workspace and every `jian*` line is stripped (root
# workspace deps + the optional `jian` feature/deps of openlark-core), so the
# image builds standalone from this repository alone.
#
# The builder intentionally runs on the *target* platform (no
# `--platform=$BUILDPLATFORM`) so multi-arch builds produce native amd64/arm64
# binaries instead of copying build-host binaries into a foreign-arch image.
FROM rust:1-bookworm AS builder
WORKDIR /src

COPY Cargo.toml Cargo.lock ./
COPY crates/openlark-collab crates/openlark-collab
COPY crates/openlark-ooxml crates/openlark-ooxml
COPY crates/openlark-core crates/openlark-core
COPY crates/openlark-wasm crates/openlark-wasm
COPY crates/openlark-server crates/openlark-server
COPY crates/openlark-cli crates/openlark-cli

RUN sed -i '/"crates\/openlark-ui"/d; /"crates\/openlark-desktop"/d; /"crates\/openlark-hosts"/d; /^jian-/d; /^openlark-ui =/d; /^noema-core =/d' Cargo.toml \
 && sed -i 's/^jian = .*/jian = []/; s/^noema = .*/noema = []/; /^jian-/d; /^noema-core =/d' crates/openlark-core/Cargo.toml \
 && sed -i 's/^noema = .*/noema = []/' crates/openlark-server/Cargo.toml \
 && ! grep -nE '^[[:space:]]*(jian-|noema-core)|\.\./(jian|noema)' Cargo.toml crates/openlark-core/Cargo.toml crates/openlark-server/Cargo.toml \
 && cargo build --release -p openlark-server -p openlark-cli

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 1000 --home-dir /data --no-create-home openlark

COPY --from=builder /src/target/release/openlark-server /usr/local/bin/openlark-server
COPY --from=builder /src/target/release/openlark /usr/local/bin/openlark
COPY docker-entrypoint.sh /docker-entrypoint.sh
RUN chmod 0755 /usr/local/bin/openlark-server /usr/local/bin/openlark /docker-entrypoint.sh \
 && mkdir -p /data/blobs \
 && chown -R openlark:openlark /data

USER openlark
ENV OPENLARK_SECURE_COOKIES=true \
    OPENLARK_DATA_DIR=/data \
    PORT=8080
VOLUME ["/data"]
EXPOSE 8080
ENTRYPOINT ["/docker-entrypoint.sh"]
