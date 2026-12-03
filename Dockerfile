# Multi-stage build for pure-Rust Jiange Server + CLI (embedded SQLite WAL)
FROM --platform=$BUILDPLATFORM rust:1.86-bookworm AS builder
WORKDIR /src

COPY Cargo.toml Cargo.lock ./
COPY crates/jiange-collab crates/jiange-collab
COPY crates/jiange-ooxml crates/jiange-ooxml
COPY crates/jiange-core crates/jiange-core
COPY crates/jiange-server crates/jiange-server
COPY crates/jiange-cli crates/jiange-cli

RUN sed -i '/"crates\/jiange-ui"/d; /"crates\/jiange-desktop"/d; /"crates\/jiange-hosts"/d; /^jian-/d; /^jiange-ui =/d' Cargo.toml \
 && cargo build --release -p jiange-server -p jiange-cli

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 1000 --home-dir /data --no-create-home jiange

COPY --from=builder /src/target/release/jiange-server /usr/local/bin/jiange-server
COPY --from=builder /src/target/release/jiange /usr/local/bin/jiange
COPY docker-entrypoint.sh /docker-entrypoint.sh
RUN chmod 0755 /usr/local/bin/jiange-server /usr/local/bin/jiange /docker-entrypoint.sh \
 && mkdir -p /data/blobs \
 && chown -R jiange:jiange /data

USER jiange
ENV JIANGE_SECURE_COOKIES=true \
    JIANGE_DATA_DIR=/data \
    PORT=8080
VOLUME ["/data"]
EXPOSE 8080
ENTRYPOINT ["/docker-entrypoint.sh"]
