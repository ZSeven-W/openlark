# Changelog

## 0.4.0

- SVG export follows the same drawing rules as the OpenLark canvas: gradients, shadows, blur, rotation, clipping, wrapped rich text, icons and form controls. It never references external images.
- Layers earlier in the list are drawn on top, as the `.op` format specifies.
- Radial and mesh gradients, shaders and image fill settings are kept when a design is read and written.

## 0.3.0

- Initial release of `@zseven-w/openpencil-sdk` backed by `openlark-core::openpencil` via WASM.
