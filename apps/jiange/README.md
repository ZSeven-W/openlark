# Jiange · 笺格纯 Rust 多端协同套件

基于 **Jian (`jian-ui` + `jian-kit` + `jian-platform`)** 与 **Axum 0.8** 构建的 100% 纯 Rust 多端 Jiange 协同套件（界面与 `apps/web` / `design/previews` 对齐，并将 Go API 服务完整替换为纯 Rust 后端）。

## 架构概览

```text
apps/jiange/
├── crates/
│   ├── jiange-core     # 跨平台域模型、电子表格公式引擎、本地 RAG、响应式断点、原生 HTTP 客户端
│   ├── jiange-server   # 纯 Rust Axum 0.8 REST + WebSocket + AI Q&A + MCP JSON-RPC 2.0 服务端
│   ├── jiange-ui       # jian-ui + jian-kit UI（主页/云盘/知识库/云文档/表格/多维表/幻灯片/画板/AI/组织/回收站）
│   ├── jiange-desktop  # winit 0.30 + wgpu 原生桌面端（支持 --embedded-server 与 --screenshot）
│   └── jiange-hosts    # Web/WASM (<canvas>) + iOS/Android/HarmonyOS C-ABI FFI
├── web/index.html      # WebGPU/WebGL2 WASM 入口页面
└── mobile/             # C 头文件、iOS JiangeMetalView.swift、Android JiangeSurfaceView.kt
```

## 快速运行

```bash
cd apps/jiange

# 1. 启动纯 Rust API 服务（替换原 Go API）
cargo run -p jiange-server -- --addr 127.0.0.1:8080

# 2. 启动原生 GPU 桌面客户端（自动识别屏幕分辨率与 HiDPI，可选 --viewport 调试）
cargo run -p jiange-desktop -- --embedded-server

# 3. 无头截图渲染（支持 home / doc / base / trash / sheet / slides / whiteboard / ai 等）
cargo run -p jiange-desktop -- --viewport 1280x800 --module home --screenshot /tmp/jiange-home.png
cargo run -p jiange-desktop -- --viewport 390x844 --module home --screenshot /tmp/jiange-mobile.png

# 4. Web / WASM 编译检查
cargo check --target wasm32-unknown-unknown -p jiange-core -p jiange-ui -p jiange-hosts

# 5. 全工作区测试
cargo test --workspace
```
