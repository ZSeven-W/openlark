#!/usr/bin/env bash
# Build the browser editor, including the font that Jian needs on wasm32.
set -euo pipefail
cd "$(dirname "$0")/.."
target_dir="${CARGO_TARGET_DIR:-target}"
out="${1:-$target_dir/openlark-web}"
cargo build --locked --target wasm32-unknown-unknown --release -p openlark-hosts
mkdir -p "$out/pkg" "$out/fonts"
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section \
  --out-dir "$out/pkg" "$target_dir/wasm32-unknown-unknown/release/openlark_hosts.wasm"
cp web/index.html web/cloud.js web/session.js web/cloud.css assets/brand/openlark-mark.svg "$out/"
cp web/fonts/SourceHanSansCN-{Regular.otf,LICENSE.txt} "$out/fonts/"
python3 scripts/subset-web-font.py "$out/fonts/SourceHanSansCN-UI.otf"
for asset in "$out"/pkg/openlark_hosts{.js,_bg.wasm} "$out"/fonts/SourceHanSansCN-{Regular,UI}.otf; do
  gzip -9 -n -c "$asset" > "$asset.gz"
  touch -r "$asset" "$asset.gz"
done
printf 'OpenLark Web: %s\n' "$out"
