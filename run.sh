#!/bin/sh
# Launch the pure-Rust OpenLark server (uses prebuilt release binary if present, or cargo run --release).
set -eu

ROOT=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
DATA_DIR="${OPENLARK_DATA_DIR:-$ROOT/data}"
DB_FILE="${OPENLARK_DB_FILE:-$DATA_DIR/openlark.db}"
ADDR="${OPENLARK_ADDR:-0.0.0.0:${PORT:-8080}}"

mkdir -p "$DATA_DIR/blobs"

if [ -x "$ROOT/target/release/openlark-server" ]; then
	exec "$ROOT/target/release/openlark-server" --addr "$ADDR" --data-file "$DB_FILE"
fi

if [ -x "$ROOT/target/release/openlark" ]; then
	exec "$ROOT/target/release/openlark" server --addr "$ADDR" --data-file "$DB_FILE"
fi

exec cargo run --manifest-path "$ROOT/Cargo.toml" --release -p openlark-cli -- server --addr "$ADDR" --data-file "$DB_FILE"
