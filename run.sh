#!/bin/sh
# Launch the pure-Rust Jiange server (uses prebuilt release binary if present, or cargo run --release).
set -eu

ROOT=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
DATA_DIR="${JIANGE_DATA_DIR:-$ROOT/data}"
DB_FILE="${JIANGE_DB_FILE:-$DATA_DIR/jiange.db}"
ADDR="${JIANGE_ADDR:-0.0.0.0:${PORT:-8080}}"

mkdir -p "$DATA_DIR/blobs"

if [ -x "$ROOT/target/release/jiange-server" ]; then
	exec "$ROOT/target/release/jiange-server" --addr "$ADDR" --data-file "$DB_FILE"
fi

if [ -x "$ROOT/target/release/jiange" ]; then
	exec "$ROOT/target/release/jiange" server --addr "$ADDR" --data-file "$DB_FILE"
fi

exec cargo run --manifest-path "$ROOT/Cargo.toml" --release -p jiange-cli -- server --addr "$ADDR" --data-file "$DB_FILE"
