#!/bin/sh
# Pure-Rust OpenLark server entrypoint
set -eu

if [ -z "${OPENLARK_ADDR:-}" ]; then
	port="${PORT:-8080}"
	case "$port" in
		:*) OPENLARK_ADDR=0.0.0.0$port ;;
		*:*) OPENLARK_ADDR=$port ;;
		*) OPENLARK_ADDR=0.0.0.0:$port ;;
	esac
	export OPENLARK_ADDR
fi

export OPENLARK_DATA_DIR="${OPENLARK_DATA_DIR:-/data}"
export OPENLARK_BLOB_DIR="${OPENLARK_BLOB_DIR:-$OPENLARK_DATA_DIR/blobs}"
mkdir -p "$OPENLARK_DATA_DIR" "$OPENLARK_BLOB_DIR"

export OPENLARK_SECURE_COOKIES="${OPENLARK_SECURE_COOKIES:-true}"
DB_FILE="${OPENLARK_DB_FILE:-$OPENLARK_DATA_DIR/openlark.db}"

exec /usr/local/bin/openlark server --addr "$OPENLARK_ADDR" --data-file "$DB_FILE"
