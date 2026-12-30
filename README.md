<p align="center">
  <img src="assets/brand/openlark-lockup.svg" width="280" alt="OpenLark" />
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
  <strong>100% 纯 Rust 的 AI 原生协同办公套件</strong><br />
  云文档 · 电子表格 · 多维表格 · 幻灯片 · 画板/脑图 · OpenPencil 设计稿 · 知识库与 Noema 记忆
</p>

<p align="center">
  <a href="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml"><img src="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android%20%7C%20HarmonyOS%20%7C%20Web-blue" alt="Platforms" />
  <a href="https://www.npmjs.com/org/zseven-w"><img src="https://img.shields.io/badge/npm-%40zseven--w-cb3837?logo=npm" alt="npm @zseven-w" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-App%20dual%20%7C%20SDK%20free-green" alt="License" /></a>
</p>

---

OpenLark 是一套可自托管的开源协同办公套件：自研二进制 CRDT 与四通道实时协同 Hub，内嵌 SQLite WAL 持久化，基于 [jian](https://github.com/ZSeven-W/jian) GPU UI 工具包（`wgpu` / `winit`）在桌面、移动端与 Web 上渲染同一套原生界面；同时提供单二进制 CLI、MCP Server，以及由 Rust WASM 驱动的 16 个 `@zseven-w/*` TypeScript SDK。

## 数据自由

你可以直接用 [中国大陆站](https://ol.zseven.cn) 或 [海外站](https://ol.zseven.tech)，也可以从第一天起就在自己的服务器上运行 OpenLark。

| 使用方式 | 目前能做什么 |
| --- | --- |
| 免费云托管 | 用 ZSeven 账号登录，网页与桌面共用 1 GB 空间。文档工作区快照上限 64 MiB，单个云附件上限 20 MiB。 |
| 自托管 | 在自己的服务器上运行协作服务，管理账号、数据卷和备份。自建账号和云端 SSO 相互独立。 |
| 从云端迁出 | 将工作区与附件一起打包，校验后导入空白自建目录。详见[迁移步骤](deploy/cloud-migration.md)。请妥善保管未加密的迁移包。 |
| 断网继续编辑 | 桌面端已打开的云工作区在断网时仍能编辑。写入失败时尝试将草稿加密保存在本机，重连后重试。同一份文档被两端改动时保留冲突副本。首次登录需要联网。 |
| 自选 AI | 知识库默认在客户端检索。手动启用模型后，问题和相关资料片段会发送到你指定的服务。支持 Chat Completions、Responses 和 Anthropic Messages。 |

### 0.6.0 · 知识中枢

在 Web 或桌面版打开「知识中枢」。把评审纪要与发布规范放进项目笔记本，查找冲突的验收门槛，核对原文，再由代码图谱找到相关测试。研究工作室可将这些证据整理成简报、讲稿和练习。参见 [60 项验收清单与当前限制](docs/knowledge-hub-acceptance.md)。

命令行可用 `openlark hub --help` 查看[本机资料问答](docs/cli-notebooks.md)、[代码图谱](docs/cli-code-graph.md)和[研究工具](docs/cli-study.md)。`openlark mcp --hub-root ./review` 只读你明确选定的资料目录。请先确认目录内容允许交给该客户端。连接团队知识时，用 [`openlark mcp --agent` 或 HTTP](docs/agent-recall.md)，为每个 Agent 单独授权。候选经验需人工复核。[补丁验证与回滚](docs/hub-experiment.md)在隔离环境演练。

### 0.5.4 工作台

从 Web 或桌面首页打开[工作台](docs/workbench.md)。可以带入 Markdown 文件夹和 Office 资料，把笔记属性变成视图，从原始单元格关联到报告、白板与演示稿，在交付前逐项审阅。

桌面端支持项目离线包和加密定时备份。自建工作区可在核对账号归属、附件和容量后迁回空白云空间。普通批量导出用于在其他工具中打开当前内容，完整恢复请使用[迁移与备份](deploy/cloud-migration.md)。

### 0.5.3 使用提示

- 在首页搜索正文或单元格。打开搜索结果或知识库引用可定位命中位置。最近访问按打开时间排列。
- 文档顶部点「专注」收起侧栏和面板，再点一次恢复。保存状态显示在编辑器顶部。
- 云托管下，打开文件并选择「分享」。默认只读，可设置 1、7 或 30 天有效期，按需生成访问密码。云文档可开启 Markdown 编辑，其他类型提供文字预览。持链接及所需密码的访客无需登录即可访问。生成新链接会替换旧链接，停止分享或移入回收站会撤销链接。
- 分享使用保存时的版本检查。网页或桌面与云端发生冲突时，先查看提示和冲突副本。请先导出未保存的修改，再进行手动覆盖或退出。

## 产品截图

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="主页" /><p align="center"><sub>主页 · 最近访问与快捷入口</sub></p></td>
    <td width="50%"><img src="docs/screenshots/doc.png" alt="云文档" /><p align="center"><sub>云文档 · 修订建议与内嵌 OpenPencil 设计稿</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/sheet.png" alt="电子表格" /><p align="center"><sub>电子表格 · 增量公式引擎</sub></p></td>
    <td><img src="docs/screenshots/base.png" alt="多维表格" /><p align="center"><sub>多维表格 · 字段、视图与分组</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/slides.png" alt="幻灯片" /><p align="center"><sub>幻灯片 · 版式、主题与演讲者模式</sub></p></td>
    <td><img src="docs/screenshots/whiteboard.png" alt="画板" /><p align="center"><sub>画板与脑图 · 流程图、脑图与小地图</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/design.png" alt="OpenPencil Studio" /><p align="center"><sub>OpenPencil Studio · 图层、画布与 AI 设计</sub></p></td>
    <td><img src="docs/screenshots/wiki.png" alt="知识库" /><p align="center"><sub>知识库 · Noema 长期记忆（Cortex / Hippocampus）</sub></p></td>
  </tr>
</table>

## 核心能力

| 模块 | 能力 |
|---|---|
| **云文档** | Fugue/RGA 文本 + LWW 块树 + Peritext 富文本 Marks 的二进制 CRDT，离线草稿与重连合并，修订建议，评论，版本历史，DOCX / Markdown / HTML 导入导出 |
| **电子表格** | 增量 DAG 公式引擎（160+ 函数，动态数组、`LET` / `LAMBDA`），协作选区光标，XLSX / CSV / TSV 读写 |
| **多维表格** | 23 种字段、7 种视图、多级分组、跨表关联与查找，CSV 导入导出 |
| **幻灯片** | 版式与主题、元素编辑、演讲者实时翻页跟随，PPTX 导入与 SVG 渲染 |
| **画板与脑图** | 无限画布、流程图与泳道、多布局脑图，Mermaid / XMind / SVG 互转 |
| **OpenPencil 设计稿** | 文档内嵌 `.op` 设计块与独立 Studio 双向同步；自动布局、无障碍 Lint、导出 HTML+Tailwind / React / CSS 变量 / ArkTS；内置 AI Harness 生成与改稿 |
| **知识库与 Noema** | Wiki 空间；Noema 长期记忆（Cortex 记忆、Hippocampus 审核队列、PageIndex 目录、BM25 + PageIndex + 图谱三路 RRF 召回）；把代码库反向生成 LLM-Wiki 与代码知识图谱 |
| **工作区 AI** | 基于文档与 Noema 记忆的 128 维 RAG 问答，SSE 流式输出，兼容 OpenAI / Anthropic 的多提供方路由 |
| **服务端与安全** | Axum 0.8 + SQLite WAL + Blob 存储，PBKDF2 / TOTP MFA / PAT，DLP、审计日志、Prometheus 指标，SHA-256 校验的备份与恢复 |
| **多端** | macOS / Windows / Linux 原生桌面；iOS / Android / HarmonyOS（C-ABI FFI）；Web（`wasm32` + WebGPU/WebGL2） |

## 快速开始

### 1. 桌面客户端

直接打开桌面版会连接 ZSeven 云服务。登录页可切换[中国大陆](https://ol.zseven.cn)和[海外](https://ol.zseven.tech)。在系统浏览器中确认登录后，桌面版会加载同一账号的网页工作区。文档与附件共用 1 GB 免费空间。点击左下角账号可查看用量、导出副本或退出当前设备。

```bash
# 启动云托管客户端
cargo run --release -p openlark-desktop

# 指定海外服务
cargo run --release -p openlark-desktop -- --server https://ol.zseven.tech

# 开发和自建部署可显式启用内嵌服务端与本地 SQLite
cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data

# 或连接到已有服务端（再开一个窗口即可体验多人实时协同）
cargo run --release -p openlark-desktop -- --server http://127.0.0.1:8080
```

在网页版打开「设置」，点击「打开桌面版」可唤起已安装的 OpenLark。如未能打开，请使用随后出现的下载链接。在 macOS 上把应用拖入「应用程序」。在 Windows 和 Linux 上先手动启动一次解压后的程序，注册 `openlark://` 链接。登录确认在系统浏览器中完成。

「设置 → 知识库问答」默认仅检索。要使用自己的模型，选择 OpenAI Chat Completions、OpenAI Responses 或 Anthropic Messages，填写地址、模型名称和密钥，点击「启用模型」。支持 HTTPS 或回环地址，可以填写含 `/v1` 的服务地址或完整接口路径。网页端要求服务允许来自当前站点的跨域请求。问题与匹配的文档片段将直接发送给所选服务，密钥仅保留在当前会话。切换协议或修改服务地址时请重新输入密钥。可随时切回「改用检索」。

在「设置 → 问题反馈」里选择「遇到问题」「功能建议」或「想吐槽」，填写后点击「提交反馈」。云托管账号的反馈仅供团队查看，不自动上传文档、附件或日志。请勿填写密码或密钥。自建版会提示前往公开的 GitHub Issues。

从 0.5.1 起，发布版桌面端启动后和运行期间每 24 小时检查一次 GitHub 稳定版，也可通过「设置 → 通用 → 检查更新」手动检查。客户端会自动下载对应架构的更新并校验 SHA-256。macOS 还会验证 Developer ID、应用标识、版本和 Gatekeeper。云端待保存修改处理完毕后，确认重启才会安装。安装目录需要当前用户具备写权限。

桌面端「设置 → 通用」可以切换 18 种界面语言。将云端文档和附件搬到自己的服务器，请参阅[云空间迁移指南](deploy/cloud-migration.md)。

### 2. 协同服务端

```bash
cargo run --release -p openlark-server -- --addr 127.0.0.1:8080 --data-file ./data/openlark.db

# 或使用 Docker（数据持久化在 /data/openlark.db 与 /data/blobs）
docker compose up -d --build
```

### 3. CLI 与 MCP Server

`openlark` 单二进制覆盖本地文件处理与远程服务端的全部客户端能力：

```bash
cargo install --path crates/openlark-cli          # 安装 `openlark` 命令

# 本地文件（无需服务端）
openlark sheet inspect budget.xlsx --detail full
openlark doc convert spec.md --out spec.docx
openlark slides render deck.pptx --slide 0 --out slide0.svg
openlark design new --template arch --out arch.op
openlark design lint arch.op
openlark design code arch.op --target react

# 知识库、Noema 记忆与代码知识图谱
openlark wiki reverse . --out ./llm-wiki         # 把代码库反向生成 LLM-Wiki + 代码知识图谱
openlark noema recall "同步协议"                  # BM25 + PageIndex + 图谱 RRF 召回

# 托管知识中枢。cn 为中国大陆 ol.zseven.cn，global 为海外 ol.zseven.tech
openlark remote health --region cn
openlark remote health --region global
# 从凭据管理器注入 OPENLARK_AGENT_TOKEN 后，按授权所在区域查询
openlark hub receipts --region cn
openlark mcp --agent --region global

# 自托管服务端（auth / workspace / drive / wiki / chat / collab / admin / ai）
export OPENLARK_SERVER=http://127.0.0.1:8080
openlark auth login --email you@example.com --password '…' --save
openlark drive list

# 备份与恢复
openlark backup --data-file ./data/openlark.db --out ./openlark-backup.tar.gz
openlark restore --data-file ./data/restored.db --archive ./openlark-backup.tar.gz

# 供 AI Agent 使用的 MCP JSON-RPC 2.0 服务
openlark mcp --transport stdio
openlark mcp --transport http --addr 127.0.0.1:8787
```

在 Claude Desktop / Cursor 等 MCP 客户端中配置：

```json
{
  "mcpServers": {
    "openlark": { "command": "openlark", "args": ["mcp", "--transport", "stdio"] }
  }
}
```

### 4. TypeScript SDK（`@zseven-w/*`）

所有 SDK 的核心逻辑都由 `crates/openlark-wasm` 编译的 Rust WASM 提供，可运行在 Node.js、浏览器与 Edge 环境：

```bash
npm install @zseven-w/sheet-sdk @zseven-w/openpencil-sdk
```

```ts
import { Workbook } from "@zseven-w/sheet-sdk";
import { OpenPencilDocument } from "@zseven-w/openpencil-sdk";

const wb = Workbook.fromCsv("Product,Units,Price\nPro,120,49\nTeam,25,299\n", "Q4");
const xlsx = await wb.toXlsxAsync();

const design = OpenPencilDocument.createStarter("ui-card");
console.log(design.lint());              // 无障碍与设计规范检查
const jsx = design.exportCode("react");  // 导出 React JSX
```

| 分层 | 包 |
|---|---|
| 引擎 | `openlark-wasm` · `ooxml` · `collab` |
| Headless SDK | `doc-sdk` · `sheet-sdk` · `base-sdk` · `slides-sdk` · `whiteboard-sdk` · `openpencil-sdk` · `wiki-sdk` |
| UI | `render-gpu` · `doc-ui` · `sheet-ui` · `base-ui` · `slides-ui` · `whiteboard-ui` |

## 工作空间结构

```text
openlark/
├── crates/
│   ├── openlark-collab/    # 二进制 CRDT（Fugue / LWW / Peritext）、wire 协议、协同表格
│   ├── openlark-ooxml/     # 零 C 依赖 ZIP DEFLATE、XXE 安全 XML、XLSX/DOCX/PPTX/CSV/MD/HTML/XMind/Mermaid
│   ├── openlark-core/      # 公式与多维表格引擎、OpenPencil 引擎、Noema 记忆、LLM-Wiki、RAG、Headless SDK
│   ├── openlark-wasm/      # wasm-bindgen 绑定，驱动 @zseven-w/* TypeScript SDK
│   ├── openlark-server/    # Axum 后端：SQLite WAL、认证与安全、4 个实时 WS Hub、MCP
│   ├── openlark-cli/       # `openlark` 单二进制 CLI 与 MCP Server
│   ├── openlark-ui/        # 基于 jian 的 GPU UI、块编辑器、OpenPencil Studio、知识库
│   ├── openlark-desktop/   # macOS / Windows / Linux 桌面应用
│   └── openlark-hosts/     # iOS / Android / HarmonyOS FFI 与 WebAssembly 宿主
├── packages/               # 16 个 @zseven-w/* TypeScript SDK（pnpm workspace）
├── mobile/                 # iOS（XcodeGen + Swift/Metal）、Android、HarmonyOS 工程与 C 头文件
├── web/                    # WASM + WebGPU/WebGL2 页面入口
├── spec/                   # 协同协议与 CRDT 黄金向量
├── deploy/                 # Helm Chart 与 Kustomize 部署清单
└── assets/brand/           # 品牌标识
```

## 实时协同端点

| 端点 | 内容 |
|---|---|
| `/api/sync?protocol=3&docId=<id>` | 云文档 CRDT：离线草稿、fence ACK、`history_epoch` 断层保护、在线光标（Awareness）、OpLog + 快照持久化 |
| `/api/sheets/{id}/ws` | 单元格变更广播与协作选区光标 |
| `/api/slides/{id}/ws` | 演讲者翻页跟随与协作光标 |
| `/api/bases/{id}/sync` | 多维表格记录与视图变更推送 |

## 开发与测试

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p openlark-collab -p openlark-ooxml -p openlark-core -p openlark-wasm --target wasm32-unknown-unknown
cargo run -p openlark-cli -- bench            # 10k 公式重算 / 50k XLSX 读写 / 100k Base 查询

pnpm install && pnpm build:wasm && pnpm -r build && pnpm test   # TypeScript SDK
```

iOS 模拟器构建：

```bash
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo build --release -p openlark-hosts --target aarch64-apple-ios-sim
cd mobile/ios && xcodegen generate
xcodebuild -project OpenLarkiOS.xcodeproj -scheme OpenLarkiOS -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build
```

## 参与贡献

欢迎提交 Issue 与 Pull Request。提交前请运行 `cargo fmt --all`、`cargo clippy` 与相关测试；提交信息使用 [Conventional Commits](https://www.conventionalcommits.org/)（如 `feat(openlark-ui): ...`）。新增界面文本需同时补齐中英文 i18n。

## 许可协议

本项目采用分组件许可，完整条款见 [LICENSE](LICENSE)：

- **应用部分**（`crates/` 中的服务端、客户端与宿主、`mobile/`、`web/`、`deploy/` 等）：个人与非商业使用免费；商业使用需事先取得商业授权。
- **SDK 部分**（`packages/*` 与 `crates/openlark-collab`、`openlark-ooxml`、`openlark-wasm`）：个人与商业使用均免费；企业二次开发需在公开位置注明基于 OpenLark SDK。

### 云端用量统计

官方云服务按天统计活跃账号、客户端类型、工作区加载、保存和附件传输次数。账号以单独的统计标识去重，按北京时间保留最近 90 个统计日。统计记录不包含文档标题、正文、附件名、IP 或 AI 提问。主动提交的反馈与用量统计分开存放，仅授权管理员可查看。自建协作服务不会向官方回传这些数据。
