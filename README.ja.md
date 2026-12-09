<p align="center">
  <img src="assets/brand/openlark-lockup.svg" width="280" alt="OpenLark" />
</p>

<p align="center">
  <a href="README.md">简体中文</a> ·
  <a href="README.en.md">English</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <b>日本語</b> ·
  <a href="README.ko.md">한국어</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.vi.md">Tiếng Việt</a>
</p>

<p align="center">
  <strong>100% ピュア Rust の AI ネイティブ共同作業オフィススイート</strong><br />
  ドキュメント · スプレッドシート · Base · スライド · ホワイトボード/マインドマップ · OpenPencil デザイン · Wiki と Noema メモリ
</p>

<p align="center">
  <a href="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml"><img src="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android%20%7C%20HarmonyOS%20%7C%20Web-blue" alt="Platforms" />
  <a href="https://www.npmjs.com/org/zseven-w"><img src="https://img.shields.io/badge/npm-%40zseven--w-cb3837?logo=npm" alt="npm @zseven-w" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-App%20dual%20%7C%20SDK%20free-green" alt="License" /></a>
</p>

---

OpenLark はセルフホスト可能なオープンソースの共同作業オフィススイートです。独自のバイナリ CRDT と 4 つのリアルタイム共同編集ハブを備え、組み込み SQLite（WAL）に永続化し、[jian](https://github.com/ZSeven-W/jian) GPU UI ツールキット（`wgpu` / `winit`）でデスクトップ・モバイル・Web に同じネイティブ UI を描画します。さらに単一バイナリの CLI、MCP サーバー、Rust WebAssembly で動く 16 個の `@zseven-w/*` TypeScript SDK を提供します。

## スクリーンショット

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="ホーム" /><p align="center"><sub>ホーム · 最近のファイルとクイック操作</sub></p></td>
    <td width="50%"><img src="docs/screenshots/doc.png" alt="ドキュメント" /><p align="center"><sub>ドキュメント · 提案編集と埋め込み OpenPencil デザイン</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/sheet.png" alt="スプレッドシート" /><p align="center"><sub>スプレッドシート · インクリメンタル数式エンジン</sub></p></td>
    <td><img src="docs/screenshots/base.png" alt="Base" /><p align="center"><sub>Base · フィールド、ビュー、グループ化</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/slides.png" alt="スライド" /><p align="center"><sub>スライド · レイアウト、テーマ、発表者モード</sub></p></td>
    <td><img src="docs/screenshots/whiteboard.png" alt="ホワイトボード" /><p align="center"><sub>ホワイトボードとマインドマップ · フローチャート、マインドマップ、ミニマップ</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/design.png" alt="OpenPencil Studio" /><p align="center"><sub>OpenPencil Studio · レイヤー、キャンバス、AI デザイン</sub></p></td>
    <td><img src="docs/screenshots/wiki.png" alt="Wiki" /><p align="center"><sub>Wiki · Noema 長期記憶（Cortex / Hippocampus）</sub></p></td>
  </tr>
</table>

## 主な機能

| モジュール | 機能 |
|---|---|
| **ドキュメント** | バイナリ CRDT（Fugue/RGA テキスト + LWW ブロックツリー + Peritext リッチテキスト Marks）、オフライン下書きと再接続時のマージ、提案編集、コメント、版履歴、DOCX / Markdown / HTML のインポート・エクスポート |
| **スプレッドシート** | インクリメンタル DAG 数式エンジン（160 以上の関数、動的配列、`LET` / `LAMBDA`）、共同編集者の選択範囲表示、XLSX / CSV / TSV の読み書き |
| **Base** | 23 種類のフィールド、7 種類のビュー、多段グループ化、テーブル間リンクとルックアップ、CSV のインポート・エクスポート |
| **スライド** | レイアウトとテーマ、要素編集、発表者のページ送りへのリアルタイム追従、PPTX インポートと SVG レンダリング |
| **ホワイトボードとマインドマップ** | 無限キャンバス、フローチャートとスイムレーン、複数レイアウトのマインドマップ、Mermaid / XMind / SVG 変換 |
| **OpenPencil デザイン** | ドキュメントに埋め込んだ `.op` デザインブロックを独立した Studio と双方向同期。オートレイアウト、アクセシビリティ Lint、HTML+Tailwind / React / CSS 変数 / ArkTS へのエクスポート、デザインの生成と修正を行う組み込み AI ハーネス |
| **Wiki と Noema** | Wiki スペース。Noema 長期記憶（Cortex レコード、Hippocampus レビューキュー、PageIndex カタログ、BM25 + PageIndex + グラフの 3 系統 RRF 想起）。コードベースから LLM-Wiki とコード知識グラフを逆生成 |
| **ワークスペース AI** | ドキュメントと Noema メモリに基づく 128 次元 RAG 質問応答、SSE ストリーミング、OpenAI / Anthropic 互換のマルチプロバイダールーティング |
| **サーバーとセキュリティ** | Axum 0.8 + SQLite WAL + Blob ストレージ、PBKDF2 / TOTP MFA / PAT、DLP、監査ログ、Prometheus メトリクス、SHA-256 検証付きバックアップと復元 |
| **プラットフォーム** | macOS / Windows / Linux のネイティブデスクトップ、C-ABI FFI による iOS / Android / HarmonyOS、`wasm32` + WebGPU/WebGL2 による Web |

## クイックスタート

### 1. デスクトップアプリ

```bash
# 組み込みサーバー + ローカル SQLite 永続化ですぐに使えます
cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data

# 既存のサーバーに接続する場合（2 つ目のウィンドウでリアルタイム共同編集を試せます）
cargo run --release -p openlark-desktop -- --server http://127.0.0.1:8080
```

### 2. 共同編集サーバー

```bash
cargo run --release -p openlark-server -- --addr 127.0.0.1:8080 --data-file ./data/openlark.db

# Docker を使う場合（データは /data/openlark.db と /data/blobs に永続化）
docker compose up -d --build
```

### 3. CLI と MCP サーバー

単一バイナリの `openlark` で、ローカルファイル処理とリモートサーバーのすべてのクライアント機能を扱えます：

```bash
cargo install --path crates/openlark-cli          # `openlark` コマンドをインストール

# ローカルファイル（サーバー不要）
openlark sheet inspect budget.xlsx --detail full
openlark doc convert spec.md --out spec.docx
openlark slides render deck.pptx --slide 0 --out slide0.svg
openlark design new --template arch --out arch.op
openlark design lint arch.op
openlark design code arch.op --target react

# Wiki、Noema メモリ、コード知識グラフ
openlark wiki reverse . --out ./llm-wiki         # コードベースから LLM-Wiki + コード知識グラフを生成
openlark noema recall "同期プロトコル"            # BM25 + PageIndex + グラフの RRF 想起

# リモートサーバー（auth / workspace / drive / wiki / chat / collab / admin / ai）
export OPENLARK_SERVER=http://127.0.0.1:8080
openlark auth login --email you@example.com --password '…' --save
openlark drive list

# バックアップと復元
openlark backup --data-file ./data/openlark.db --out ./openlark-backup.tar.gz
openlark restore --data-file ./data/restored.db --archive ./openlark-backup.tar.gz

# AI エージェント向け MCP JSON-RPC 2.0 サーバー
openlark mcp --transport stdio
openlark mcp --transport http --addr 127.0.0.1:8787
```

Claude Desktop や Cursor などの MCP クライアントでの設定例：

```json
{
  "mcpServers": {
    "openlark": { "command": "openlark", "args": ["mcp", "--transport", "stdio"] }
  }
}
```

### 4. TypeScript SDK（`@zseven-w/*`）

すべての SDK の中核ロジックは `crates/openlark-wasm` からコンパイルされた Rust WASM で、Node.js・ブラウザ・エッジ環境で動作します：

```bash
npm install @zseven-w/sheet-sdk @zseven-w/openpencil-sdk
```

```ts
import { Workbook } from "@zseven-w/sheet-sdk";
import { OpenPencilDocument } from "@zseven-w/openpencil-sdk";

const wb = Workbook.fromCsv("Product,Units,Price\nPro,120,49\nTeam,25,299\n", "Q4");
const xlsx = await wb.toXlsxAsync();

const design = OpenPencilDocument.createStarter("ui-card");
console.log(design.lint());              // アクセシビリティとデザインシステムのチェック
const jsx = design.exportCode("react");  // React JSX をエクスポート
```

| レイヤー | パッケージ |
|---|---|
| エンジン | `openlark-wasm` · `ooxml` · `collab` |
| ヘッドレス SDK | `doc-sdk` · `sheet-sdk` · `base-sdk` · `slides-sdk` · `whiteboard-sdk` · `openpencil-sdk` · `wiki-sdk` |
| UI | `render-gpu` · `doc-ui` · `sheet-ui` · `base-ui` · `slides-ui` · `whiteboard-ui` |

## リポジトリ構成

```text
openlark/
├── crates/
│   ├── openlark-collab/    # バイナリ CRDT（Fugue / LWW / Peritext）、ワイヤープロトコル、共同編集テーブル
│   ├── openlark-ooxml/     # C 依存なしの ZIP DEFLATE、XXE 安全な XML、XLSX/DOCX/PPTX/CSV/MD/HTML/XMind/Mermaid
│   ├── openlark-core/      # 数式・Base エンジン、OpenPencil エンジン、Noema メモリ、LLM-Wiki、RAG、ヘッドレス SDK
│   ├── openlark-wasm/      # @zseven-w/* TypeScript SDK を支える wasm-bindgen バインディング
│   ├── openlark-server/    # Axum バックエンド：SQLite WAL、認証とセキュリティ、4 つのリアルタイム WS ハブ、MCP
│   ├── openlark-cli/       # 単一バイナリの `openlark` CLI と MCP サーバー
│   ├── openlark-ui/        # jian 上の GPU UI：ブロックエディタ、OpenPencil Studio、Wiki
│   ├── openlark-desktop/   # macOS / Windows / Linux デスクトップアプリ
│   └── openlark-hosts/     # iOS / Android / HarmonyOS の FFI と WebAssembly ホスト
├── packages/               # 16 個の @zseven-w/* TypeScript SDK（pnpm workspace）
├── mobile/                 # iOS（XcodeGen + Swift/Metal）、Android、HarmonyOS プロジェクトと C ヘッダー
├── web/                    # WASM + WebGPU/WebGL2 の Web エントリ
├── spec/                   # 共同編集プロトコルと CRDT ゴールデンベクター
├── deploy/                 # Helm チャートと Kustomize マニフェスト
└── assets/brand/           # ブランドアセット
```

## リアルタイム共同編集エンドポイント

| エンドポイント | 内容 |
|---|---|
| `/api/sync?protocol=3&docId=<id>` | ドキュメント CRDT：オフライン下書き、fence ACK、`history_epoch` 欠落保護、オンラインカーソル（Awareness）、OpLog + スナップショット永続化 |
| `/api/sheets/{id}/ws` | セル変更のブロードキャストと共同編集者の選択範囲 |
| `/api/slides/{id}/ws` | 発表者のページ送り追従と共同編集者のカーソル |
| `/api/bases/{id}/sync` | Base のレコードとビュー変更のプッシュ |

## 開発とテスト

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p openlark-collab -p openlark-ooxml -p openlark-core -p openlark-wasm --target wasm32-unknown-unknown
cargo run -p openlark-cli -- bench            # 1 万数式の再計算 / 5 万行 XLSX 読み書き / 10 万件 Base クエリ

pnpm install && pnpm build:wasm && pnpm -r build && pnpm test   # TypeScript SDK
```

iOS シミュレーター向けビルド：

```bash
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo build --release -p openlark-hosts --target aarch64-apple-ios-sim
cd mobile/ios && xcodegen generate
xcodebuild -project OpenLarkiOS.xcodeproj -scheme OpenLarkiOS -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build
```

## コントリビュート

Issue と Pull Request を歓迎します。提出前に `cargo fmt --all`、`cargo clippy`、関連テストを実行し、コミットメッセージは [Conventional Commits](https://www.conventionalcommits.org/) 形式（例：`feat(openlark-ui): ...`）で書いてください。UI テキストを追加する場合は中国語と英語の i18n を両方追加してください。

## ライセンス

OpenLark はコンポーネントごとのライセンスを採用しています。全文は [LICENSE](LICENSE) を参照してください：

- **アプリケーション部分**（`crates/` のサーバー・クライアント・ホスト、および `mobile/`、`web/`、`deploy/` など）：個人・非商用利用は無料。商用利用には事前に商用ライセンスの取得が必要です。
- **SDK 部分**（`packages/*` と `crates/openlark-collab`、`openlark-ooxml`、`openlark-wasm`）：個人・商用ともに無料。企業が SDK を改変・二次開発する場合は、OpenLark SDK に基づくことを公開の場所に明記する必要があります。
