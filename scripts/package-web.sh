#!/usr/bin/env bash
# Package the two JS entry points. Keep the generated ABI and split table
# together under a content-derived URL for users who edit across a deployment.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:?output directory}
input=${2:?directory with pkg and fonts}
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp/src/pkg" "$tmp/static/pkg" "$tmp/static/fonts" "$out/assets"
cp web/*.js "$tmp/src/"
for locale in web/labels/*.json; do
  cp "$locale" "$tmp/static/ui-${locale##*/}"
done
cp "$input"/pkg/{openlark_hosts.js,modules.js} "$tmp/src/pkg/"
cp "$input"/pkg/*.wasm "$tmp/static/pkg/"
cp "$input"/fonts/*.{otf,txt} "$tmp/static/fonts/"
cp web/fonts/noto-color-emoji{.ttf,-license.txt} "$tmp/static/fonts/"
python3 scripts/subset-emoji.py "$tmp/static/fonts/noto-color-emoji-ui.ttf"
compress() {
  local f origin
  for f in "$@"; do
    origin="$input/${f#"$assets"/}"
    if [[ -f "$origin.gz" ]] && cmp -s "$origin" "$f"; then
      cp "$origin.gz" "$f.gz"
    else
      gzip -9 -n -c "$f" > "$f.gz"
    fi
    touch -r "$f" "$f.gz"
  done
}
assets="$tmp/static"
compress "$assets"/pkg/*.wasm "$assets"/fonts/*.{otf,ttf}
python3 scripts/package-web-cdn.py "$assets" "$tmp/src/pkg/cdn.js"
cat web/cloud.css web/home.css web/account.css web/dialogs.css web/workspace.css >"$tmp/src/app.css"
bun build "$tmp/src/app.css" --minify --outdir "$tmp/static"
python3 scripts/package-web-home.py prepare "$assets" "$tmp/src/pkg/home.js"
bun build "$tmp/src/app.js" "$tmp/src/editor.js" \
  --target browser --format esm --minify --outdir "$tmp/static"
if [[ -n "${OPENLARK_PAGES_PROJECT:-}" ]]; then
  bun build "$tmp/src/start-home.js" --target browser --format iife --minify --outfile "$tmp/start.js"
fi
python3 - "$tmp/static" "$out" <<'PY'
from pathlib import Path
from hashlib import sha256
import sys, shutil
source, dest = map(Path, sys.argv[1:])
digest = sha256()
launcher = source.parent / "start.js"
if launcher.exists():
    for dependency in (launcher, Path("web/edge-entry.html"), Path("assets/brand/openlark-mark.svg")):
        digest.update(sha256(dependency.read_bytes()).digest())
for f in sorted(source.rglob('*')):
    if f.is_file() and f.suffix != ".gz":
        digest.update(f.relative_to(source).as_posix().encode())
        digest.update(sha256(f.read_bytes()).digest())
version=digest.hexdigest()[:16]
print('Web assets',version)
shutil.copytree(source,dest/'assets'/version,dirs_exist_ok=True)
(dest/'index.html').write_text(Path('web/index.html').read_text().replace('assets/VERSION/',f'assets/{version}/'))
(dest/'bundle-id').write_text(version+'\n')
PY
cp assets/brand/openlark-mark.svg "$out/"
assets="$out/assets/$(cat "$out/bundle-id")"
compress "$assets"/*.json "$assets"/*.js "$assets"/*.css
if [[ -n "${OPENLARK_PAGES_PROJECT:-}" ]]; then
  python3 scripts/package-web-home.py finish "$out" "$tmp/start.js"
fi
