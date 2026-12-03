# OpenLark (Pure-Rust Office & Collaboration Suite)

<p align="center">
  <img src="assets/brand/openlark-lockup.svg" width="240" alt="OpenLark" />
</p>

<p align="center">
  <b>简体中文</b> ·
  <a href="README.en.md">English</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.ko.md">한국어</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <strong>100% 纯 Rust 全栈协同办公套件：云文档 + 电子表格 + 多维表格 + 幻灯片 + 画板/脑图 + 知识库</strong><br />
  <sub>自定义 Fugue/LWW/Peritext 二进制 CRDT · 四通道实时协同 WebSocket Hub · 内嵌 SQLite WAL · WebGPU/wgpu 原生跨端渲染 · 单二进制 CLI 与 MCP Server</sub>
</p>

---

## 工作空间结构 / Pure-Rust Workspace

```text
openlark/
├── Cargo.toml                  # 纯 Rust 8-crate Workspace (100% 无 Go / 无 Node.js / 无 TypeScript)
├── assets/brand/               # 官方品牌标识与 SVG/PNG 资源
├── crates/
│   ├── openlark-collab/          # Fugue 文本 RGA / LWW 块树 / Peritext 富文本 Marks / 二进制 wire 协议 / 协同表格
│   ├── openlark-ooxml/           # 零外部 C 库 ZIP DEFLATE、XXE 安全 XML、XLSX/DOCX/PPTX/CSV/MD/HTML/XMind/Mermaid 双向转换 & SVG 渲染
│   ├── openlark-core/            # 增量公式引擎 (160+ 函数/动态数组/LET/LAMBDA)、多维表格引擎 (23 字段/7 视图)、Headless SDK、128 维 RAG、异步 Sync Handle
│   ├── openlark-server/          # Axum 0.8 后端：SQLite WAL + Blobs、PBKDF2/TOTP MFA/PAT、DLP/审计/Prometheus、4 大实时 WS Hub、MCP
│   ├── openlark-cli/             # 单二进制 CLI (`sheet`/`doc`/`slides`/`board`/`base`/`remote`/`server`/`backup`/`restore`/`bench`/`mcp`)
│   ├── openlark-ui/              # 基于 jian (`wgpu`/`winit`) 的多端 GPU UI、块级协同编辑器与多客户端实时同步状态管理
│   ├── openlark-desktop/         # macOS / Windows / Linux 原生桌面应用（支持内嵌服务端 + SQLite 持久化 + Sync Wake）
│   └── openlark-hosts/           # iOS / Android / HarmonyOS C-ABI FFI 动态静态库 + WebAssembly (`wasm32-unknown-unknown`) 宿主
├── mobile/                     # iOS (`OpenLarkiOS` XcodeGen + Swift/Metal)、Android & HarmonyOS 接入工程与 C 头文件
├── web/                        # WASM + WebGPU/WebGL2 静态页面入口
├── spec/vectors/               # CRDT 编码/消息/状态/恢复黄金交叉验证向量
└── deploy/                     # Kubernetes Helm Chart & Kustomize 生产部署清单
```

---

## 实时协同协议与端点 / Real-Time Collaboration Hubs

- **云文档二进制 CRDT** (`/api/sync?protocol=3&docId=<id>`): 客户端运行 `openlark_collab::Doc` + `SyncClient`，支持离线草稿、fence ACK、`history_epoch` 断层保护、在线 Peer 光标/头像 (`Awareness`)、SQLite OpLog + 快照持久化。
- **电子表格协同** (`/api/sheets/{id}/ws`): 实时单元格变更广播 (`SheetCellsPatched`) 与协作选区光标 (`SheetCursor`)，结合增量 DAG 公式重算。
- **幻灯片放映跟随** (`/api/slides/{id}/ws`): 演讲者实时页码控制 (`SlidesPresenter`) 与协作光标 (`SlidesCursor`)。
- **多维表格协同** (`/api/bases/{id}/sync`): 记录/视图变更实时推送 (`BaseChanged`)。

---

## 快速开始 / Quick Start

### 1. 运行全量测试与性能基准

```bash
# 运行全部 8 个 crate 的单元与集成测试（含两视图实时协同 E2E）
cargo test --workspace
cargo test -p openlark-core --features native-http
cargo test -p openlark-ui --features native-http

# 验证 WebAssembly 目标编译
cargo check -p openlark-collab -p openlark-ooxml -p openlark-core -p openlark-ui -p openlark-hosts --target wasm32-unknown-unknown

# 运行纯 Rust 性能基准套件（10k 公式重算 / 50k XLSX 读写 / 100k Base 查询）
cargo run -p openlark-cli -- bench
```

### 2. 启动纯 Rust 协同服务端 & 桌面客户端

```bash
# 启动持久化服务端 (SQLite WAL + Blobs)
cargo run --release -p openlark-server -- --addr 127.0.0.1:8080 --data-file ./data/openlark.db

# 或启动带内嵌持久化服务端的原生桌面应用
cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data

# 或通过第二个桌面窗口连接同一服务端测试多人实时协同
cargo run --release -p openlark-desktop -- --server http://127.0.0.1:8080
```

### 3. CLI、备份恢复与 MCP Server

```bash
# 本地文件无依赖处理
cargo run -p openlark-cli -- sheet inspect budget.xlsx --detail full
cargo run -p openlark-cli -- doc convert spec.md --out spec.docx
cargo run -p openlark-cli -- slides render deck.pptx --slide 0 --out slide0.svg

# SHA-256 校验全量备份与恢复
cargo run -p openlark-cli -- backup --data-file ./data/openlark.db --out ./openlark-backup.tar.gz
cargo run -p openlark-cli -- restore --data-file ./data/restored.db --archive ./openlark-backup.tar.gz

# 启动 AI Agent MCP JSON-RPC 2.0 服务 (stdio 或 HTTP/SSE)
cargo run -p openlark-cli -- mcp --transport stdio
cargo run -p openlark-cli -- mcp --transport http --addr 127.0.0.1:8787
```

### 4. Docker 一键部署

```bash
docker compose up -d --build
# 服务监听 http://localhost:8080 ，数据持久化在 /data/openlark.db 与 /data/blobs
```

---

## iOS / 移动端构建

```bash
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo build --release -p openlark-hosts --target aarch64-apple-ios-sim
cd mobile/ios && xcodegen generate
xcodebuild -project OpenLarkiOS.xcodeproj -scheme OpenLarkiOS -configuration Release -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build
```
