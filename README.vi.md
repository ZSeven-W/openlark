<p align="center">
  <img src="assets/brand/openlark-lockup.svg" width="280" alt="OpenLark" />
</p>

<p align="center">
  <a href="README.md">简体中文</a> ·
  <a href="README.en.md">English</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.ko.md">한국어</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.ru.md">Русский</a> ·
  <b>Tiếng Việt</b>
</p>

<p align="center">
  <strong>Bộ ứng dụng văn phòng cộng tác viết 100% bằng Rust, tích hợp AI từ gốc</strong><br />
  Tài liệu · Bảng tính · Base · Trình chiếu · Bảng vẽ &amp; sơ đồ tư duy · Thiết kế OpenPencil · Wiki &amp; bộ nhớ Noema
</p>

<p align="center">
  <a href="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml"><img src="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android%20%7C%20HarmonyOS%20%7C%20Web-blue" alt="Platforms" />
  <a href="https://www.npmjs.com/org/zseven-w"><img src="https://img.shields.io/badge/npm-%40zseven--w-cb3837?logo=npm" alt="npm @zseven-w" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-App%20dual%20%7C%20SDK%20free-green" alt="License" /></a>
</p>

---

OpenLark là bộ ứng dụng văn phòng cộng tác mã nguồn mở, tự cài đặt được trên máy chủ của bạn. Dự án tự xây dựng CRDT nhị phân và bốn kênh cộng tác thời gian thực, lưu dữ liệu vào SQLite nhúng (WAL), và hiển thị cùng một giao diện gốc trên máy tính, điện thoại và web thông qua bộ công cụ giao diện GPU [jian](https://github.com/ZSeven-W/jian) (`wgpu` / `winit`). Đi kèm là một CLI dạng một tệp chạy, một MCP server cho AI agent, và 16 SDK TypeScript `@zseven-w/*` chạy bằng Rust WebAssembly.

## Ảnh chụp màn hình

Giao diện tiếng Việt với dữ liệu demo tiếng Việt (`OPENLARK_LOCALE=vi`, xem [Ngôn ngữ và dữ liệu demo](#ngôn-ngữ-và-dữ-liệu-demo)).

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/vi/home.png" alt="Trang chủ" /><p align="center"><sub>Trang chủ · tài liệu gần đây và thao tác nhanh</sub></p></td>
    <td width="50%"><img src="docs/screenshots/vi/doc.png" alt="Tài liệu" /><p align="center"><sub>Tài liệu · góp ý chỉnh sửa và soạn thảo theo khối</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/vi/sheet.png" alt="Bảng tính" /><p align="center"><sub>Bảng tính · công thức tự tính lại</sub></p></td>
    <td><img src="docs/screenshots/vi/base.png" alt="Base" /><p align="center"><sub>Base · trường dữ liệu, view và nhóm</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/vi/slides.png" alt="Trình chiếu" /><p align="center"><sub>Trình chiếu · bố cục, chủ đề và chế độ thuyết trình</sub></p></td>
    <td><img src="docs/screenshots/vi/whiteboard.png" alt="Bảng vẽ" /><p align="center"><sub>Bảng vẽ &amp; sơ đồ tư duy · lưu đồ, sơ đồ tư duy và bản đồ thu nhỏ</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/vi/design.png" alt="OpenPencil Studio" /><p align="center"><sub>OpenPencil Studio · lớp, khung vẽ và thiết kế bằng AI</sub></p></td>
    <td><img src="docs/screenshots/vi/wiki.png" alt="Wiki" /><p align="center"><sub>Wiki · bộ nhớ dài hạn Noema</sub></p></td>
  </tr>
</table>

## Tính năng

| Phân hệ | Khả năng |
|---|---|
| **Tài liệu** | CRDT nhị phân (văn bản Fugue/RGA + cây khối LWW + định dạng Peritext), soạn khi mất mạng rồi tự gộp khi có mạng, góp ý chỉnh sửa, bình luận, lịch sử phiên bản, nhập/xuất DOCX / Markdown / HTML |
| **Bảng tính** | Bộ máy công thức tính lại theo phần thay đổi (160+ hàm, mảng động, `LET` / `LAMBDA`), thấy vùng chọn của người cùng sửa, đọc/ghi XLSX / CSV / TSV |
| **Base** | 23 loại trường, 7 loại view, nhóm lồng nhau, liên kết và tra cứu giữa các bảng, nhập/xuất CSV |
| **Trình chiếu** | Bố cục và chủ đề, sửa từng thành phần, người xem đi theo người trình bày theo thời gian thực, nhập PPTX và xuất SVG |
| **Bảng vẽ &amp; sơ đồ tư duy** | Khung vẽ vô hạn, lưu đồ và swimlane, sơ đồ tư duy nhiều kiểu bố cục, chuyển đổi Mermaid / XMind / SVG |
| **Thiết kế OpenPencil** | Khối thiết kế `.op` nhúng trong tài liệu, đồng bộ hai chiều với Studio riêng; tự dàn bố cục, kiểm tra khả năng tiếp cận, xuất HTML+Tailwind / React / CSS variables / ArkTS; có sẵn AI để tạo và chỉnh thiết kế |
| **Wiki &amp; Noema** | Không gian wiki; bộ nhớ dài hạn Noema (bản ghi Cortex, hàng chờ duyệt Hippocampus, mục lục PageIndex, truy xuất kết hợp RRF trên BM25 + PageIndex + đồ thị); chuyển cả codebase thành LLM-Wiki và đồ thị tri thức code |
| **AI cho không gian làm việc** | Hỏi đáp RAG 128 chiều trên tài liệu và bộ nhớ Noema, trả lời dạng luồng SSE, định tuyến nhiều nhà cung cấp tương thích OpenAI / Anthropic |
| **Máy chủ &amp; bảo mật** | Axum 0.8 + SQLite WAL + lưu trữ tệp, PBKDF2 / xác thực 2 lớp TOTP / mã truy cập cá nhân, chống rò rỉ dữ liệu (DLP), nhật ký kiểm tra, số liệu Prometheus, sao lưu và khôi phục có kiểm SHA-256 |
| **Nền tảng** | Ứng dụng máy tính gốc trên macOS / Windows / Linux; iOS / Android / HarmonyOS qua C-ABI FFI; web qua `wasm32` + WebGPU/WebGL2 |

## Bắt đầu nhanh

### 1. Ứng dụng máy tính

```bash
# Máy chủ nhúng + lưu dữ liệu SQLite tại máy, mở là dùng
cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data

# Hoặc kết nối tới máy chủ có sẵn (mở thêm một cửa sổ để thử cộng tác thời gian thực)
cargo run --release -p openlark-desktop -- --server http://127.0.0.1:8080
```

#### Ngôn ngữ và dữ liệu demo

Giao diện có tiếng Trung giản thể, tiếng Anh và tiếng Việt. Đổi ngôn ngữ bằng nút ngôn ngữ ở thanh bên (xoay vòng 中 → EN → VI) hoặc **Cài đặt → Ngôn ngữ**, hay chọn ngôn ngữ khi khởi động bằng `OPENLARK_LOCALE`. Không gian demo theo `OPENLARK_DEMO_LOCALE` (không đặt thì theo `OPENLARK_LOCALE`) và chỉ được tạo một lần, lúc thư mục dữ liệu được tạo mới:

```bash
# Giao diện tiếng Việt + không gian demo tiếng Việt
OPENLARK_LOCALE=vi cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data-vi

# Giao diện tiếng Anh + không gian demo tiếng Anh
OPENLARK_LOCALE=en cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data-en
```

### 2. Máy chủ cộng tác

```bash
cargo run --release -p openlark-server -- --addr 127.0.0.1:8080 --data-file ./data/openlark.db

# Hoặc chạy bằng Docker (dữ liệu nằm ở /data/openlark.db và /data/blobs)
docker compose up -d --build
```

### 3. CLI và MCP server

Một tệp chạy `openlark` duy nhất xử lý tệp tại máy và mọi khả năng phía người dùng của máy chủ từ xa:

```bash
cargo install --path crates/openlark-cli          # cài lệnh `openlark`

# Tệp tại máy (không cần máy chủ)
openlark sheet inspect budget.xlsx --detail full
openlark doc convert spec.md --out spec.docx
openlark slides render deck.pptx --slide 0 --out slide0.svg
openlark design new --template arch --out arch.op
openlark design lint arch.op
openlark design code arch.op --target react

# Wiki, bộ nhớ Noema và đồ thị tri thức code
openlark wiki reverse . --out ./llm-wiki         # chuyển codebase thành LLM-Wiki + đồ thị tri thức code
openlark noema recall "sync protocol"            # truy xuất RRF trên BM25 + PageIndex + đồ thị

# Máy chủ từ xa (auth / workspace / drive / wiki / chat / collab / admin / ai)
export OPENLARK_SERVER=http://127.0.0.1:8080
openlark auth login --email you@example.com --password '…' --save
openlark drive list

# Sao lưu và khôi phục
openlark backup --data-file ./data/openlark.db --out ./openlark-backup.tar.gz
openlark restore --data-file ./data/restored.db --archive ./openlark-backup.tar.gz

# MCP server JSON-RPC 2.0 cho AI agent
openlark mcp --transport stdio
openlark mcp --transport http --addr 127.0.0.1:8787
```

Khai báo trong ứng dụng hỗ trợ MCP như Claude Desktop hoặc Cursor:

```json
{
  "mcpServers": {
    "openlark": { "command": "openlark", "args": ["mcp", "--transport", "stdio"] }
  }
}
```

### 4. SDK TypeScript (`@zseven-w/*`)

Phần lõi của mọi SDK là Rust biên dịch sang WebAssembly từ `crates/openlark-wasm`, nên chạy được trên Node.js, trình duyệt và môi trường edge:

```bash
npm install @zseven-w/sheet-sdk @zseven-w/openpencil-sdk
```

```ts
import { Workbook } from "@zseven-w/sheet-sdk";
import { OpenPencilDocument } from "@zseven-w/openpencil-sdk";

const wb = Workbook.fromCsv("Product,Units,Price\nPro,120,49\nTeam,25,299\n", "Q4");
const xlsx = await wb.toXlsxAsync();

const design = OpenPencilDocument.createStarter("ui-card");
console.log(design.lint());              // kiểm tra khả năng tiếp cận và quy chuẩn thiết kế
const jsx = design.exportCode("react");  // xuất React JSX
```

| Tầng | Gói |
|---|---|
| Bộ máy | `openlark-wasm` · `ooxml` · `collab` |
| SDK không giao diện | `doc-sdk` · `sheet-sdk` · `base-sdk` · `slides-sdk` · `whiteboard-sdk` · `openpencil-sdk` · `wiki-sdk` |
| Giao diện | `render-gpu` · `doc-ui` · `sheet-ui` · `base-ui` · `slides-ui` · `whiteboard-ui` |

## Cấu trúc kho mã

```text
openlark/
├── crates/
│   ├── openlark-collab/    # CRDT nhị phân (Fugue / LWW / Peritext), giao thức truyền, bảng cộng tác
│   ├── openlark-ooxml/     # ZIP DEFLATE không phụ thuộc C, XML chống XXE, XLSX/DOCX/PPTX/CSV/MD/HTML/XMind/Mermaid
│   ├── openlark-core/      # Bộ máy công thức và Base, bộ máy OpenPencil, bộ nhớ Noema, LLM-Wiki, RAG, SDK không giao diện
│   ├── openlark-wasm/      # Liên kết wasm-bindgen cho các SDK TypeScript @zseven-w/*
│   ├── openlark-server/    # Backend Axum: SQLite WAL, xác thực và bảo mật, 4 kênh WS thời gian thực, MCP
│   ├── openlark-cli/       # CLI `openlark` một tệp chạy và MCP server
│   ├── openlark-ui/        # Giao diện GPU trên jian: trình soạn khối, OpenPencil Studio, wiki
│   ├── openlark-desktop/   # Ứng dụng máy tính macOS / Windows / Linux
│   └── openlark-hosts/     # FFI cho iOS / Android / HarmonyOS và host WebAssembly
├── packages/               # 16 SDK TypeScript @zseven-w/* (pnpm workspace)
├── mobile/                 # Dự án iOS (XcodeGen + Swift/Metal), Android, HarmonyOS và header C
├── web/                    # Điểm vào web WASM + WebGPU/WebGL2
├── spec/                   # Giao thức cộng tác và bộ dữ liệu mẫu chuẩn cho CRDT
├── deploy/                 # Helm chart và manifest Kustomize
└── assets/brand/           # Tài nguyên thương hiệu
```

## Điểm kết nối cộng tác thời gian thực

| Điểm kết nối | Truyền gì |
|---|---|
| `/api/sync?protocol=3&docId=<id>` | CRDT tài liệu: bản nháp ngoại tuyến, xác nhận fence, chống hụt dữ liệu bằng `history_epoch`, con trỏ người cùng sửa (awareness), lưu oplog + snapshot |
| `/api/sheets/{id}/ws` | Phát thay đổi ô và vùng chọn của người cùng sửa |
| `/api/slides/{id}/ws` | Người xem đi theo người trình bày và con trỏ người cùng sửa |
| `/api/bases/{id}/sync` | Đẩy thay đổi bản ghi và view của Base |

## Phát triển và kiểm thử

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p openlark-collab -p openlark-ooxml -p openlark-core -p openlark-wasm --target wasm32-unknown-unknown
cargo run -p openlark-cli -- bench            # 10k lần tính lại công thức / 50k lần đọc-ghi XLSX / 100k truy vấn Base

pnpm install && pnpm build:wasm && pnpm -r build && pnpm test   # SDK TypeScript
```

Build cho trình giả lập iOS:

```bash
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo build --release -p openlark-hosts --target aarch64-apple-ios-sim
cd mobile/ios && xcodegen generate
xcodebuild -project OpenLarkiOS.xcodeproj -scheme OpenLarkiOS -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build
```

## Đóng góp

Hoan nghênh issue và pull request. Trước khi gửi, hãy chạy `cargo fmt --all`, `cargo clippy` và các test liên quan, và viết commit theo chuẩn [Conventional Commits](https://www.conventionalcommits.org/) (ví dụ `feat(openlark-ui): ...`). Chữ mới trên giao diện cần có bản dịch tiếng Trung và tiếng Anh trong i18n.

## Giấy phép

OpenLark dùng giấy phép theo từng thành phần; xem toàn văn tại [LICENSE](LICENSE). Bản tóm tắt dưới đây chỉ để tham khảo, khi có khác biệt thì LICENSE là căn cứ:

- **Phần ứng dụng** (máy chủ, ứng dụng người dùng và host trong `crates/`, cùng `mobile/`, `web/`, `deploy/`…): miễn phí cho cá nhân và mục đích phi thương mại; dùng thương mại phải xin giấy phép thương mại trước.
- **Phần SDK** (`packages/*` và `crates/openlark-collab`, `openlark-ooxml`, `openlark-wasm`): miễn phí cho cá nhân và thương mại; doanh nghiệp sửa hoặc xây dựng trên SDK phải công khai rằng sản phẩm dựa trên OpenLark SDK.
