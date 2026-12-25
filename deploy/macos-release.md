# macOS release

The release workflow builds native Apple Silicon and Intel executables in jobs without signing credentials. The separate signing jobs use a temporary keychain on a GitHub-hosted Mac. They receive only the binaries from the current run.

Configure the GitHub environment `macos-release` for version tags (`v*.*.*`) only. Store these as environment secrets.

- `CSC_LINK` holds the base64-encoded Developer ID Application PKCS#12 identity. `CSC_KEY_PASSWORD` unlocks that archive.
- `APPLE_TEAM_ID` identifies the certificate team. The certificate fingerprint is pinned in `scripts/release-macos.sh`. Review it when rotating the identity.
- `APPLE_API_KEY` holds the PEM contents of the App Store Connect team key. `APPLE_API_KEY_ID` and `APPLE_API_ISSUER` identify that key and its issuer.

The tag must match the Cargo workspace version. Only publish the two `openlark-signed-*` artifacts after both jobs succeed. These include the stapled application ZIP and the signed command line tools. The short-lived `unsigned-*` artifacts are inputs for the signing jobs. Do not distribute them. A failed notarization or Gatekeeper assessment stops packaging.

To verify an extracted app, run the following on macOS.

```sh
codesign --verify --deep --strict --verbose=2 OpenLark.app
codesign -dv --verbose=4 OpenLark.app
xcrun stapler validate OpenLark.app
spctl --assess --type execute --verbose=2 OpenLark.app
```
