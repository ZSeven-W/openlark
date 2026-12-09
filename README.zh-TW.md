<p align="center">
  <img src="assets/brand/openlark-lockup.svg" width="280" alt="OpenLark" />
</p>

<p align="center">
  <a href="README.md">简体中文</a> ·
  <a href="README.en.md">English</a> ·
  <b>繁體中文</b> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.ko.md">한국어</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.vi.md">Tiếng Việt</a>
</p>

<p align="center">
  <strong>100% 純 Rust 的 AI 原生協同辦公套件</strong><br />
  雲文件 · 試算表 · 多維表格 · 簡報 · 白板/心智圖 · OpenPencil 設計稿 · 知識庫與 Noema 記憶
</p>

<p align="center">
  <a href="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml"><img src="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android%20%7C%20HarmonyOS%20%7C%20Web-blue" alt="Platforms" />
  <a href="https://www.npmjs.com/org/zseven-w"><img src="https://img.shields.io/badge/npm-%40zseven--w-cb3837?logo=npm" alt="npm @zseven-w" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-App%20dual%20%7C%20SDK%20free-green" alt="License" /></a>
</p>

---

OpenLark 是一套可自行託管的開源協同辦公套件：自研二進位 CRDT 與四通道即時協同 Hub，內嵌 SQLite WAL 持久化，透過 [jian](https://github.com/ZSeven-W/jian) GPU UI 工具組（`wgpu` / `winit`）在桌面、行動裝置與 Web 上渲染同一套原生介面；同時提供單一執行檔 CLI、MCP Server，以及由 Rust WASM 驅動的 16 個 `@zseven-w/*` TypeScript SDK。

## 產品截圖

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="首頁" /><p align="center"><sub>首頁 · 最近存取與快捷入口</sub></p></td>
    <td width="50%"><img src="docs/screenshots/doc.png" alt="雲文件" /><p align="center"><sub>雲文件 · 修訂建議與內嵌 OpenPencil 設計稿</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/sheet.png" alt="試算表" /><p align="center"><sub>試算表 · 增量公式引擎</sub></p></td>
    <td><img src="docs/screenshots/base.png" alt="多維表格" /><p align="center"><sub>多維表格 · 欄位、檢視與分組</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/slides.png" alt="簡報" /><p align="center"><sub>簡報 · 版面配置、主題與簡報者模式</sub></p></td>
    <td><img src="docs/screenshots/whiteboard.png" alt="白板" /><p align="center"><sub>白板與心智圖 · 流程圖、心智圖與小地圖</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/design.png" alt="OpenPencil Studio" /><p align="center"><sub>OpenPencil Studio · 圖層、畫布與 AI 設計</sub></p></td>
    <td><img src="docs/screenshots/wiki.png" alt="知識庫" /><p align="center"><sub>知識庫 · Noema 長期記憶（Cortex / Hippocampus）</sub></p></td>
  </tr>
</table>

## 核心能力

| 模組 | 能力 |
|---|---|
| **雲文件** | Fugue/RGA 文字 + LWW 區塊樹 + Peritext 富文字 Marks 的二進位 CRDT，離線草稿與重新連線合併，修訂建議，評論，版本歷史，DOCX / Markdown / HTML 匯入匯出 |
| **試算表** | 增量 DAG 公式引擎（160+ 函式、動態陣列、`LET` / `LAMBDA`），協作選取游標，XLSX / CSV / TSV 讀寫 |
| **多維表格** | 23 種欄位、7 種檢視、多層分組、跨表關聯與查閱，CSV 匯入匯出 |
| **簡報** | 版面配置與主題、元素編輯、簡報者即時翻頁跟隨，PPTX 匯入與 SVG 渲染 |
| **白板與心智圖** | 無限畫布、流程圖與泳道、多種版面心智圖，Mermaid / XMind / SVG 互轉 |
| **OpenPencil 設計稿** | 文件內嵌 `.op` 設計區塊並與獨立 Studio 雙向同步；自動版面配置、無障礙 Lint、匯出 HTML+Tailwind / React / CSS 變數 / ArkTS；內建 AI Harness 生成與修改設計 |
| **知識庫與 Noema** | Wiki 空間；Noema 長期記憶（Cortex 記憶、Hippocampus 審核佇列、PageIndex 目錄、BM25 + PageIndex + 圖譜三路 RRF 召回）；將程式碼庫反向生成 LLM-Wiki 與程式碼知識圖譜 |
| **工作區 AI** | 以文件與 Noema 記憶為依據的 128 維 RAG 問答，SSE 串流輸出，相容 OpenAI / Anthropic 的多供應商路由 |
| **伺服器與安全** | Axum 0.8 + SQLite WAL + Blob 儲存，PBKDF2 / TOTP MFA / PAT，DLP、稽核日誌、Prometheus 指標，SHA-256 校驗的備份與還原 |
| **多端** | macOS / Windows / Linux 原生桌面；iOS / Android / HarmonyOS（C-ABI FFI）；Web（`wasm32` + WebGPU/WebGL2） |

## 快速開始

### 1. 桌面用戶端

```bash
# 內嵌伺服器 + 本機 SQLite 持久化，開箱即用
cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data

# 或連線到既有伺服器（再開一個視窗即可體驗多人即時協同）
cargo run --release -p openlark-desktop -- --server http://127.0.0.1:8080
```

### 2. 協同伺服器

```bash
cargo run --release -p openlark-server -- --addr 127.0.0.1:8080 --data-file ./data/openlark.db

# 或使用 Docker（資料持久化於 /data/openlark.db 與 /data/blobs）
docker compose up -d --build
```

### 3. CLI 與 MCP Server

`openlark` 單一執行檔涵蓋本機檔案處理與遠端伺服器的全部用戶端能力：

```bash
cargo install --path crates/openlark-cli          # 安裝 `openlark` 指令

# 本機檔案（無需伺服器）
openlark sheet inspect budget.xlsx --detail full
openlark doc convert spec.md --out spec.docx
openlark slides render deck.pptx --slide 0 --out slide0.svg
openlark design new --template arch --out arch.op
openlark design lint arch.op
openlark design code arch.op --target react

# 知識庫、Noema 記憶與程式碼知識圖譜
openlark wiki reverse . --out ./llm-wiki         # 將程式碼庫反向生成 LLM-Wiki + 程式碼知識圖譜
openlark noema recall "同步協定"                  # BM25 + PageIndex + 圖譜 RRF 召回

# 遠端伺服器（auth / workspace / drive / wiki / chat / collab / admin / ai）
export OPENLARK_SERVER=http://127.0.0.1:8080
openlark auth login --email you@example.com --password '…' --save
openlark drive list

# 備份與還原
openlark backup --data-file ./data/openlark.db --out ./openlark-backup.tar.gz
openlark restore --data-file ./data/restored.db --archive ./openlark-backup.tar.gz

# 供 AI Agent 使用的 MCP JSON-RPC 2.0 服務
openlark mcp --transport stdio
openlark mcp --transport http --addr 127.0.0.1:8787
```

在 Claude Desktop / Cursor 等 MCP 用戶端中設定：

```json
{
  "mcpServers": {
    "openlark": { "command": "openlark", "args": ["mcp", "--transport", "stdio"] }
  }
}
```

### 4. TypeScript SDK（`@zseven-w/*`）

所有 SDK 的核心邏輯皆由 `crates/openlark-wasm` 編譯的 Rust WASM 提供，可在 Node.js、瀏覽器與 Edge 環境執行：

```bash
npm install @zseven-w/sheet-sdk @zseven-w/openpencil-sdk
```

```ts
import { Workbook } from "@zseven-w/sheet-sdk";
import { OpenPencilDocument } from "@zseven-w/openpencil-sdk";

const wb = Workbook.fromCsv("Product,Units,Price\nPro,120,49\nTeam,25,299\n", "Q4");
const xlsx = await wb.toXlsxAsync();

const design = OpenPencilDocument.createStarter("ui-card");
console.log(design.lint());              // 無障礙與設計規範檢查
const jsx = design.exportCode("react");  // 匯出 React JSX
```

| 分層 | 套件 |
|---|---|
| 引擎 | `openlark-wasm` · `ooxml` · `collab` |
| Headless SDK | `doc-sdk` · `sheet-sdk` · `base-sdk` · `slides-sdk` · `whiteboard-sdk` · `openpencil-sdk` · `wiki-sdk` |
| UI | `render-gpu` · `doc-ui` · `sheet-ui` · `base-ui` · `slides-ui` · `whiteboard-ui` |

## 專案結構

```text
openlark/
├── crates/
│   ├── openlark-collab/    # 二進位 CRDT（Fugue / LWW / Peritext）、wire 協定、協同表格
│   ├── openlark-ooxml/     # 零 C 相依 ZIP DEFLATE、XXE 安全 XML、XLSX/DOCX/PPTX/CSV/MD/HTML/XMind/Mermaid
│   ├── openlark-core/      # 公式與多維表格引擎、OpenPencil 引擎、Noema 記憶、LLM-Wiki、RAG、Headless SDK
│   ├── openlark-wasm/      # wasm-bindgen 綁定，驅動 @zseven-w/* TypeScript SDK
│   ├── openlark-server/    # Axum 後端：SQLite WAL、驗證與安全、4 個即時 WS Hub、MCP
│   ├── openlark-cli/       # `openlark` 單一執行檔 CLI 與 MCP Server
│   ├── openlark-ui/        # 基於 jian 的 GPU UI、區塊編輯器、OpenPencil Studio、知識庫
│   ├── openlark-desktop/   # macOS / Windows / Linux 桌面應用程式
│   └── openlark-hosts/     # iOS / Android / HarmonyOS FFI 與 WebAssembly 宿主
├── packages/               # 16 個 @zseven-w/* TypeScript SDK（pnpm workspace）
├── mobile/                 # iOS（XcodeGen + Swift/Metal）、Android、HarmonyOS 專案與 C 標頭檔
├── web/                    # WASM + WebGPU/WebGL2 網頁入口
├── spec/                   # 協同協定與 CRDT 黃金向量
├── deploy/                 # Helm Chart 與 Kustomize 部署清單
└── assets/brand/           # 品牌標誌
```

## 即時協同端點

| 端點 | 內容 |
|---|---|
| `/api/sync?protocol=3&docId=<id>` | 雲文件 CRDT：離線草稿、fence ACK、`history_epoch` 斷層保護、線上游標（Awareness）、OpLog + 快照持久化 |
| `/api/sheets/{id}/ws` | 儲存格變更廣播與協作選取游標 |
| `/api/slides/{id}/ws` | 簡報者翻頁跟隨與協作游標 |
| `/api/bases/{id}/sync` | 多維表格記錄與檢視變更推送 |

## 開發與測試

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p openlark-collab -p openlark-ooxml -p openlark-core -p openlark-wasm --target wasm32-unknown-unknown
cargo run -p openlark-cli -- bench            # 10k 公式重算 / 50k XLSX 讀寫 / 100k Base 查詢

pnpm install && pnpm build:wasm && pnpm -r build && pnpm test   # TypeScript SDK
```

iOS 模擬器建置：

```bash
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo build --release -p openlark-hosts --target aarch64-apple-ios-sim
cd mobile/ios && xcodegen generate
xcodebuild -project OpenLarkiOS.xcodeproj -scheme OpenLarkiOS -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build
```

## 參與貢獻

歡迎提交 Issue 與 Pull Request。提交前請執行 `cargo fmt --all`、`cargo clippy` 與相關測試；提交訊息請使用 [Conventional Commits](https://www.conventionalcommits.org/)（如 `feat(openlark-ui): ...`）。新增介面文字時需同時補齊中英文 i18n。

## 授權條款

本專案採用分元件授權，完整條款請見 [LICENSE](LICENSE)：

- **應用程式部分**（`crates/` 中的伺服器、用戶端與宿主，以及 `mobile/`、`web/`、`deploy/` 等）：個人與非商業使用免費；商業使用須事先取得商業授權。
- **SDK 部分**（`packages/*` 與 `crates/openlark-collab`、`openlark-ooxml`、`openlark-wasm`）：個人與商業使用皆免費；企業進行二次開發須於公開位置註明基於 OpenLark SDK。
