#!/usr/bin/env bash
# Packs target/release/openlark-desktop for the machine it runs on.
# Usage: scripts/package-desktop.sh <output folder>
set -euo pipefail

out=${1:?output folder}
root=$(cd "$(dirname "$0")/.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)
bin=$root/target/release/openlark-desktop
assets=$root/crates/openlark-desktop/assets
# Ask the compiler: `uname` in Git Bash on Windows ARM reports x86_64.
host=$(rustc -vV | sed -n 's/^host: //p')
arch=${host%%-*}
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

case $host in
*-apple-darwin)
  app=$work/OpenLark.app/Contents
  mkdir -p "$app/MacOS" "$app/Resources" "$work/icon.iconset"
  cp "$bin" "$app/MacOS/openlark-desktop"
  for size in 16 32 128 256 512; do
    sips -z $size $size "$root/assets/brand/openlark-mark.png" \
      --out "$work/icon.iconset/icon_${size}x$size.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) "$root/assets/brand/openlark-mark.png" \
      --out "$work/icon.iconset/icon_${size}x$size@2x.png" >/dev/null
  done
  iconutil -c icns "$work/icon.iconset" -o "$app/Resources/OpenLark.icns"
  cat >"$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>openlark-desktop</string>
  <key>CFBundleIconFile</key><string>OpenLark</string>
  <key>CFBundleIdentifier</key><string>dev.openlark.desktop</string>
  <key>CFBundleName</key><string>OpenLark</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
  # Without a signature of its own, even an ad-hoc one, macOS calls the app damaged.
  codesign --force --sign - "$work/OpenLark.app"
  ditto -c -k --keepParent "$work/OpenLark.app" "$out/openlark-desktop-v$version-macos-$arch.zip"
  ;;
*-windows-*)
  cp "$bin.exe" "$work/OpenLark.exe"
  (cd "$work" && 7z a -bso0 "$(cygpath -w "$out")\\openlark-desktop-v$version-windows-$arch.zip" OpenLark.exe)
  ;;
*-linux-*)
  name=openlark-desktop-v$version-linux-$arch
  mkdir "$work/$name"
  cp "$bin" "$work/$name/openlark-desktop"
  cp "$assets/icon.png" "$work/$name/openlark.png"
  tar -C "$work" -czf "$out/$name.tar.gz" "$name"
  ;;
*)
  echo "no package format for $host" >&2
  exit 1
  ;;
esac
ls -l "$out"
