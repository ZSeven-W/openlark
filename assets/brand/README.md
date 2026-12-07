# OpenLark 品牌资源

- `openlark-mark.svg`：独立图形标志，透明背景。
- `openlark-wordmark.svg`：深色文字标志，适用于浅色背景。
- `openlark-wordmark-light.svg`：浅色文字标志，适用于深色背景。
- `openlark-lockup.svg` / `openlark-lockup-light.svg`：图形与文字组合版。
- `openlark-apple-touch-icon.png`：180×180，白色背景，用于添加到手机主屏幕。
- `icon-192.svg` / `icon-512.svg`：白底应用图标（PWA / 桌面安装）。
- 同名 `.png` 为透明背景导出：图形 1024×1024、字标 4460×980、组合版 2505×512。

上述 SVG 全部使用路径绘制，缩放时不依赖用户本机字体。字标轮廓由 Nunito ExtraBold（800）
生成，按 [SIL Open Font License 1.1](NUNITO-OFL.txt) 使用。原生客户端中的图形标志见
`crates/openlark-ui/src/icons.rs` 的 `openlark_logo`，与 `openlark-mark.svg` 保持同一路径。
