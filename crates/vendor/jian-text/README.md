# Patched jian-text 0.2.0

A copy of [`jian-text` 0.2.0](https://crates.io/crates/jian-text/0.2.0) (MIT) with one
change in `src/layout.rs`: `system_fallback_families` adds system fonts to the end of
every font stack.

Without it, Windows paints simplified Chinese characters as empty boxes, because the
fallback font is chosen for the character 今 alone and is usually a Japanese one. macOS
has the same problem with symbols such as ⌘ and ✓.

To remove it once a jian release includes the fix: delete this folder, the
`[patch.crates-io]` entry and `exclude` in the root `Cargo.toml`, and raise the jian
versions. `crates/openlark-desktop/tests/system_fonts.rs` checks the result.
