#!/usr/bin/env bash
# CI signing is deliberately separate from compilation. Downloaded build
# artifacts are only signed and archived, never run with release credentials.
set -euo pipefail
umask 077
: "${APPLE_TEAM_ID:?}" "${CSC_LINK:?}" "${CSC_KEY_PASSWORD:?}"
: "${APPLE_API_KEY:?}" "${APPLE_API_KEY_ID:?}" "${APPLE_API_ISSUER:?}"
target=${1:?macOS target triple}
case "$target" in aarch64-apple-darwin|x86_64-apple-darwin) ;; *) exit 2 ;; esac
arch=${target%%-*}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[[ "${GITHUB_REF_NAME:?}" == "v$version" ]]
out=$PWD/dist
mkdir -p "$out"
work=$(mktemp -d)
chain=$work/openlark.keychain-db
cleanup() {
  security delete-keychain "$chain" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT
pass=$(openssl rand -hex 32)
security create-keychain -p "$pass" "$chain"
security set-keychain-settings -lut 7200 "$chain"
security unlock-keychain -p "$pass" "$chain"
security list-keychains -d user -s "$chain" "$HOME/Library/Keychains/login.keychain-db"
printf %s "$CSC_LINK" | base64 -D > "$work/signing.p12"
security import "$work/signing.p12" -k "$chain" -P "$CSC_KEY_PASSWORD" -T /usr/bin/codesign >/dev/null
rm "$work/signing.p12"
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$pass" "$chain" >/dev/null
export MACOS_SIGN_IDENTITY=75DDAA9A066FD2EF4ECABADF5481224AFAB00532
security find-identity -v -p codesigning "$chain" | grep -F "$MACOS_SIGN_IDENTITY" | grep -F "Developer ID Application:" | grep -F "($APPLE_TEAM_ID)"
key="$work/AuthKey_$APPLE_API_KEY_ID.p8"
printf '%s\n' "$APPLE_API_KEY" > "$key"
unset CSC_LINK CSC_KEY_PASSWORD APPLE_API_KEY pass
export OPENLARK_TARGET="$target"
bin="target/$target/release"
chmod +x "$bin"/{openlark,openlark-server,openlark-desktop}
bash scripts/package-desktop.sh "$work"
zip=openlark-desktop-v$version-macos-$arch.zip
mkdir "$work/submit"
ditto -x -k "$work/$zip" "$work/submit"
app="$work/submit/OpenLark.app"
for exe in openlark openlark-server; do
  file="$work/submit/$exe"
  cp "$bin/$exe" "$file"
  codesign --force --timestamp --options runtime --sign "$MACOS_SIGN_IDENTITY" "$file"
  codesign --verify --strict "$file"
done
ditto -c -k "$work/submit" "$work/submit.zip"
auth=(--key "$key" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER")
xcrun notarytool submit "$work/submit.zip" "${auth[@]}" --wait --timeout 30m --output-format json > "$work/result.json"
cat "$work/result.json"
if [[ "$(plutil -extract status raw "$work/result.json")" != Accepted ]]; then
  xcrun notarytool log "$(plutil -extract id raw "$work/result.json")" "${auth[@]}" || true
  exit 1
fi
xcrun stapler staple "$app"
xcrun stapler validate "$app"
codesign --verify --deep --strict --verbose=2 "$app"
spctl --assess --type execute --verbose=2 "$app"
ditto -c -k --keepParent "$app" "$out/$zip"
name=openlark-v$version-macos-$arch
mkdir "$work/$name"
cp "$work/submit/openlark" "$work/submit/openlark-server" LICENSE README.md "$work/$name/"
COPYFILE_DISABLE=1 tar -C "$work" -czf "$out/$name.tar.gz" "$name"
