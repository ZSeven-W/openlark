<p align="center">
  <img src="assets/brand/openlark-lockup.svg" width="280" alt="OpenLark" />
</p>

<p align="center">
  <a href="README.md">简体中文</a> ·
  <b>English</b> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.ko.md">한국어</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <strong>A 100% pure-Rust, AI-native collaborative office suite</strong><br />
  Docs · Sheets · Base · Slides · Whiteboard &amp; MindMap · OpenPencil designs · Wiki &amp; Noema memory
</p>

<p align="center">
  <a href="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml"><img src="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android%20%7C%20HarmonyOS%20%7C%20Web-blue" alt="Platforms" />
  <a href="https://www.npmjs.com/org/zseven-w"><img src="https://img.shields.io/badge/npm-%40zseven--w-cb3837?logo=npm" alt="npm @zseven-w" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-App%20dual%20%7C%20SDK%20free-green" alt="License" /></a>
</p>

---

OpenLark is a self-hostable, open-source collaborative office suite. It ships its own binary CRDT and four real-time collaboration hubs, persists to embedded SQLite (WAL), and renders one native interface on desktop, mobile and the web through the [jian](https://github.com/ZSeven-W/jian) GPU UI toolkit (`wgpu` / `winit`). It also provides a single-binary CLI, an MCP server, and 16 `@zseven-w/*` TypeScript SDKs powered by Rust WebAssembly.

## Your data, your choice

Start with [the hosted app in mainland China](https://ol.zseven.cn) or [the international site](https://ol.zseven.tech). You can also run the collaboration server on your own infrastructure.

- **Free hosting.** Each ZSeven account gets 1 GB across Web and desktop. A workspace snapshot can be up to 64 MiB and each cloud attachment up to 20 MiB.
- **Self-hosting.** Run your own server and manage your own data volumes, accounts and backups. [Move a hosted workspace and its attachments](deploy/cloud-migration.md) into a fresh directory on your server. Keep the unencrypted archive private.
- **Connection interrupted?** Keep editing an already open desktop workspace. Failed saves try to keep an encrypted recovery draft. Sync resumes on reconnect. Competing document edits are preserved as separate copies. Initial sign-in requires a connection.
- **Choose your AI provider.** Search runs on the client by default. Only enable a provider if you want your questions and matching excerpts sent to that endpoint. Chat Completions, Responses and Anthropic Messages are supported.

### Knowledge hub in 0.6.0

Open the knowledge hub on Web or desktop. Compare conflicting requirements in a notebook, follow the evidence to a test in the code graph, and turn the findings into a brief, script or quiz. See the [acceptance checklist and current limits](docs/knowledge-hub-acceptance.md).

Run `openlark hub --help` for [notebooks](docs/cli-notebooks.md), [code graphs](docs/cli-code-graph.md) and [research](docs/cli-study.md). Use `openlark mcp --hub-root ./review` for read-only access to a directory you have cleared for that client. For a shared service, give each client [a separate grant via HTTP or `openlark mcp --agent`](docs/agent-recall.md). Proposed lessons need human review. [Patch trials](docs/hub-experiment.md) run in isolation.

### New in 0.5.4

Open Workbench from the web or desktop home screen. Import a folder or archive, connect notes and live spreadsheet values, review changes across files, and publish a fixed client edition. The desktop app can prepare offline projects and scheduled encrypted backups. Import a verified self-hosted archive into an empty cloud workspace after checking account ownership and available storage. See the [Workbench guide](docs/workbench.md) and [migration steps](deploy/cloud-migration.md) for details and format limits.

### New in 0.5.3

Find text and spreadsheet cells, jump to evidence from search and Q&A, and switch to focus mode while writing. Hosted links are view-only by default. Choose an expiry of 1, 7 or 30 days and an optional password. Anyone with the link and required password can open the shared text without signing in. You can enable Markdown edits for documents. Creating a replacement, revoking the link or moving the file to trash invalidates the previous link.

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="Home" /><p align="center"><sub>Home · recent files and quick actions</sub></p></td>
    <td width="50%"><img src="docs/screenshots/doc.png" alt="Docs" /><p align="center"><sub>Docs · suggested edits and an embedded OpenPencil design</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/sheet.png" alt="Sheets" /><p align="center"><sub>Sheets · incremental formula engine</sub></p></td>
    <td><img src="docs/screenshots/base.png" alt="Base" /><p align="center"><sub>Base · fields, views and grouping</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/slides.png" alt="Slides" /><p align="center"><sub>Slides · layouts, themes and presenter mode</sub></p></td>
    <td><img src="docs/screenshots/whiteboard.png" alt="Whiteboard" /><p align="center"><sub>Whiteboard &amp; MindMap · flowcharts, mind maps and minimap</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/design.png" alt="OpenPencil Studio" /><p align="center"><sub>OpenPencil Studio · layers, canvas and AI design</sub></p></td>
    <td><img src="docs/screenshots/wiki.png" alt="Wiki" /><p align="center"><sub>Wiki · Noema long-term memory (Cortex / Hippocampus)</sub></p></td>
  </tr>
</table>

## Features

| Module | Capabilities |
|---|---|
| **Docs** | Binary CRDT (Fugue/RGA text + LWW block tree + Peritext rich-text marks), offline drafts merged on reconnect, suggested edits, comments, version history, DOCX / Markdown / HTML import and export |
| **Sheets** | Incremental DAG formula engine (160+ functions, dynamic arrays, `LET` / `LAMBDA`), live collaborator selections, XLSX / CSV / TSV read and write |
| **Base** | 23 field types, 7 view types, nested grouping, cross-table links and lookups, CSV import and export |
| **Slides** | Layouts and themes, element editing, live presenter follow-along, PPTX import and SVG rendering |
| **Whiteboard &amp; MindMap** | Infinite canvas, flowcharts and swimlanes, multi-layout mind maps, Mermaid / XMind / SVG conversion |
| **OpenPencil designs** | `.op` design blocks embedded in docs, kept in two-way sync with a standalone Studio; auto layout, accessibility lint, export to HTML+Tailwind / React / CSS variables / ArkTS; built-in AI harness for generating and refining designs |
| **Wiki &amp; Noema** | Wiki spaces; Noema long-term memory (Cortex records, Hippocampus review queue, PageIndex catalog, three-way RRF recall over BM25 + PageIndex + graph); reverse-engineer a codebase into an LLM-Wiki and code knowledge graph |
| **Workspace AI** | 128-dim RAG Q&A over docs and Noema memories, SSE streaming, multi-provider routing compatible with OpenAI / Anthropic |
| **Server &amp; security** | Axum 0.8 + SQLite WAL + blob storage, PBKDF2 / TOTP MFA / PATs, DLP, audit logs, Prometheus metrics, SHA-256-verified backup and restore |
| **Platforms** | Native desktop on macOS / Windows / Linux; iOS / Android / HarmonyOS via C-ABI FFI; web via `wasm32` + WebGPU/WebGL2 |

## Quick start

### 1. Desktop app

```bash
# Embedded server + local SQLite persistence, ready to use
cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data

# Or connect to an existing server (open a second window to try live collaboration)
cargo run --release -p openlark-desktop -- --server http://127.0.0.1:8080
```

### 2. Collaboration server

```bash
cargo run --release -p openlark-server -- --addr 127.0.0.1:8080 --data-file ./data/openlark.db

# Or with Docker (data persists in /data/openlark.db and /data/blobs)
docker compose up -d --build
```

### 3. CLI and MCP server

The single `openlark` binary covers local file processing and every client capability of a remote server:

```bash
cargo install --path crates/openlark-cli          # installs the `openlark` command

# Local files (no server needed)
openlark sheet inspect budget.xlsx --detail full
openlark doc convert spec.md --out spec.docx
openlark slides render deck.pptx --slide 0 --out slide0.svg
openlark design new --template arch --out arch.op
openlark design lint arch.op
openlark design code arch.op --target react

# Wiki, Noema memory and the code knowledge graph
openlark wiki reverse . --out ./llm-wiki         # turn a codebase into an LLM-Wiki + code knowledge graph
openlark noema recall "sync protocol"            # RRF recall over BM25 + PageIndex + graph

# Hosted knowledge hub. Use cn for ol.zseven.cn or global for ol.zseven.tech
openlark remote health --region cn
openlark remote health --region global
# Provide OPENLARK_AGENT_TOKEN via a secret manager and choose the grant's region
openlark hub receipts --region cn
openlark mcp --agent --region global

# Self-hosted server (auth / workspace / drive / wiki / chat / collab / admin / ai)
export OPENLARK_SERVER=http://127.0.0.1:8080
openlark auth login --email you@example.com --password '…' --save
openlark drive list

# Backup and restore
openlark backup --data-file ./data/openlark.db --out ./openlark-backup.tar.gz
openlark restore --data-file ./data/restored.db --archive ./openlark-backup.tar.gz

# MCP JSON-RPC 2.0 server for AI agents
openlark mcp --transport stdio
openlark mcp --transport http --addr 127.0.0.1:8787
```

Configure it in an MCP client such as Claude Desktop or Cursor:

```json
{
  "mcpServers": {
    "openlark": { "command": "openlark", "args": ["mcp", "--transport", "stdio"] }
  }
}
```

### 4. TypeScript SDKs (`@zseven-w/*`)

The core logic of every SDK is Rust compiled to WebAssembly from `crates/openlark-wasm`, so it runs in Node.js, browsers and edge runtimes:

```bash
npm install @zseven-w/sheet-sdk @zseven-w/openpencil-sdk
```

```ts
import { Workbook } from "@zseven-w/sheet-sdk";
import { OpenPencilDocument } from "@zseven-w/openpencil-sdk";

const wb = Workbook.fromCsv("Product,Units,Price\nPro,120,49\nTeam,25,299\n", "Q4");
const xlsx = await wb.toXlsxAsync();

const design = OpenPencilDocument.createStarter("ui-card");
console.log(design.lint());              // accessibility and design-system checks
const jsx = design.exportCode("react");  // export React JSX
```

| Layer | Packages |
|---|---|
| Engines | `openlark-wasm` · `ooxml` · `collab` |
| Headless SDKs | `doc-sdk` · `sheet-sdk` · `base-sdk` · `slides-sdk` · `whiteboard-sdk` · `openpencil-sdk` · `wiki-sdk` |
| UI | `render-gpu` · `doc-ui` · `sheet-ui` · `base-ui` · `slides-ui` · `whiteboard-ui` |

## Repository layout

```text
openlark/
├── crates/
│   ├── openlark-collab/    # Binary CRDT (Fugue / LWW / Peritext), wire protocol, collaborative tables
│   ├── openlark-ooxml/     # ZIP DEFLATE with no C deps, XXE-safe XML, XLSX/DOCX/PPTX/CSV/MD/HTML/XMind/Mermaid
│   ├── openlark-core/      # Formula and Base engines, OpenPencil engine, Noema memory, LLM-Wiki, RAG, headless SDK
│   ├── openlark-wasm/      # wasm-bindgen bindings that power the @zseven-w/* TypeScript SDKs
│   ├── openlark-server/    # Axum backend: SQLite WAL, auth and security, 4 real-time WS hubs, MCP
│   ├── openlark-cli/       # The single-binary `openlark` CLI and MCP server
│   ├── openlark-ui/        # GPU UI on jian: block editor, OpenPencil Studio, wiki
│   ├── openlark-desktop/   # macOS / Windows / Linux desktop app
│   └── openlark-hosts/     # iOS / Android / HarmonyOS FFI and the WebAssembly host
├── packages/               # 16 @zseven-w/* TypeScript SDKs (pnpm workspace)
├── mobile/                 # iOS (XcodeGen + Swift/Metal), Android and HarmonyOS projects, C headers
├── web/                    # WASM + WebGPU/WebGL2 web entry point
├── spec/                   # Collaboration protocol and CRDT golden vectors
├── deploy/                 # Helm chart and Kustomize manifests
└── assets/brand/           # Brand assets
```

## Real-time collaboration endpoints

| Endpoint | What it carries |
|---|---|
| `/api/sync?protocol=3&docId=<id>` | Docs CRDT: offline drafts, fence ACKs, `history_epoch` gap protection, live cursors (awareness), oplog + snapshot persistence |
| `/api/sheets/{id}/ws` | Cell-change broadcasts and collaborator selections |
| `/api/slides/{id}/ws` | Presenter follow-along and collaborator cursors |
| `/api/bases/{id}/sync` | Base record and view change pushes |

## Development and tests

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p openlark-collab -p openlark-ooxml -p openlark-core -p openlark-wasm --target wasm32-unknown-unknown
cargo run -p openlark-cli -- bench            # 10k formula recalcs / 50k XLSX read-write / 100k Base queries

pnpm install && pnpm build:wasm && pnpm -r build && pnpm test   # TypeScript SDKs
```

iOS simulator build:

```bash
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo build --release -p openlark-hosts --target aarch64-apple-ios-sim
cd mobile/ios && xcodegen generate
xcodebuild -project OpenLarkiOS.xcodeproj -scheme OpenLarkiOS -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build
```

## Contributing

Issues and pull requests are welcome. Before submitting, run `cargo fmt --all`, `cargo clippy` and the relevant tests, and write commit messages in [Conventional Commits](https://www.conventionalcommits.org/) form (for example `feat(openlark-ui): ...`). New UI text needs both Chinese and English i18n entries.

## License

OpenLark uses a per-component license; see [LICENSE](LICENSE) for the full terms:

- **Application** (the server, clients and hosts in `crates/`, plus `mobile/`, `web/`, `deploy/` and so on): free for personal and non-commercial use; commercial use requires a commercial license obtained in advance.
- **SDKs** (`packages/*` and `crates/openlark-collab`, `openlark-ooxml`, `openlark-wasm`): free for personal and commercial use; companies that modify or build on the SDKs must state publicly that their work is based on the OpenLark SDK.
