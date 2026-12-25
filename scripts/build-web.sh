#!/usr/bin/env bash
# Build the authenticated home and a size-optimized, split WebAssembly editor.
set -euo pipefail
cd "$(dirname "$0")/.."
target_dir="${CARGO_TARGET_DIR:-target}"
out="${1:-$target_dir/openlark-web}"
for tool in cargo wasm-bindgen wasm-opt wasm-split python3 bun; do
  command -v "$tool" >/dev/null || { echo "Missing $tool" >&2; exit 1; }
done
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/pkg" "$work/fonts"
CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
  cargo build --locked --target wasm32-unknown-unknown --release -p openlark-hosts
# Names are needed only during the split, not in any published module.
wasm-bindgen --target web --no-typescript --remove-producers-section --out-dir "$work" \
  "$target_dir/wasm32-unknown-unknown/release/openlark_hosts.wasm"
cp "$work/openlark_hosts.js" "$work/pkg/"
python3 scripts/split-web-wasm.py "$work/openlark_hosts_bg.wasm" "$work/pkg"
cp web/fonts/SourceHanSansCN-{Regular.otf,LICENSE.txt} "$work/fonts/"
python3 scripts/subset-web-font.py "$work/fonts/SourceHanSansCN-UI.otf"
bash scripts/package-web.sh "$out" "$work"
printf 'OpenLark Web: %s\n' "$out"
node scripts/check-web-bundle.mjs "$out"
