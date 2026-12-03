#!/bin/sh
# Pure-Rust startup hook: launch OpenLark server via run.sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
cd "$ROOT"
exec "$ROOT/run.sh"
