#!/bin/sh
# Pure-Rust Jiange server entrypoint
set -eu

if [ -z "${JIANGE_ADDR:-}" ]; then
	port="${PORT:-8080}"
	case "$port" in
		:*) JIANGE_ADDR=0.0.0.0$port ;;
		*:*) JIANGE_ADDR=$port ;;
		*) JIANGE_ADDR=0.0.0.0:$port ;;
	esac
	export JIANGE_ADDR
fi

export JIANGE_DATA_DIR="${JIANGE_DATA_DIR:-/data}"
export JIANGE_BLOB_DIR="${JIANGE_BLOB_DIR:-$JIANGE_DATA_DIR/blobs}"
mkdir -p "$JIANGE_DATA_DIR" "$JIANGE_BLOB_DIR"

export JIANGE_SECURE_COOKIES="${JIANGE_SECURE_COOKIES:-true}"
DB_FILE="${JIANGE_DB_FILE:-$JIANGE_DATA_DIR/jiange.db}"

exec /usr/local/bin/jiange server --addr "$JIANGE_ADDR" --data-file "$DB_FILE"
