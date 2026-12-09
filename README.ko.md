<p align="center">
  <img src="assets/brand/openlark-lockup.svg" width="280" alt="OpenLark" />
</p>

<p align="center">
  <a href="README.md">简体中文</a> ·
  <a href="README.en.md">English</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <b>한국어</b> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.vi.md">Tiếng Việt</a>
</p>

<p align="center">
  <strong>100% 순수 Rust로 만든 AI 네이티브 협업 오피스 제품군</strong><br />
  문서 · 스프레드시트 · Base · 슬라이드 · 화이트보드/마인드맵 · OpenPencil 디자인 · 위키와 Noema 메모리
</p>

<p align="center">
  <a href="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml"><img src="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android%20%7C%20HarmonyOS%20%7C%20Web-blue" alt="Platforms" />
  <a href="https://www.npmjs.com/org/zseven-w"><img src="https://img.shields.io/badge/npm-%40zseven--w-cb3837?logo=npm" alt="npm @zseven-w" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-App%20dual%20%7C%20SDK%20free-green" alt="License" /></a>
</p>

---

OpenLark는 직접 호스팅할 수 있는 오픈소스 협업 오피스 제품군입니다. 자체 바이너리 CRDT와 4개의 실시간 협업 허브를 갖추고, 내장 SQLite(WAL)에 데이터를 저장하며, [jian](https://github.com/ZSeven-W/jian) GPU UI 툴킷(`wgpu` / `winit`)으로 데스크톱·모바일·웹에서 같은 네이티브 UI를 렌더링합니다. 또한 단일 바이너리 CLI, MCP 서버, Rust WebAssembly 기반의 `@zseven-w/*` TypeScript SDK 16종을 제공합니다.

## 스크린샷

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="홈" /><p align="center"><sub>홈 · 최근 파일과 빠른 작업</sub></p></td>
    <td width="50%"><img src="docs/screenshots/doc.png" alt="문서" /><p align="center"><sub>문서 · 수정 제안과 내장 OpenPencil 디자인</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/sheet.png" alt="스프레드시트" /><p align="center"><sub>스프레드시트 · 증분 수식 엔진</sub></p></td>
    <td><img src="docs/screenshots/base.png" alt="Base" /><p align="center"><sub>Base · 필드, 보기, 그룹화</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/slides.png" alt="슬라이드" /><p align="center"><sub>슬라이드 · 레이아웃, 테마, 발표자 모드</sub></p></td>
    <td><img src="docs/screenshots/whiteboard.png" alt="화이트보드" /><p align="center"><sub>화이트보드와 마인드맵 · 순서도, 마인드맵, 미니맵</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/design.png" alt="OpenPencil Studio" /><p align="center"><sub>OpenPencil Studio · 레이어, 캔버스, AI 디자인</sub></p></td>
    <td><img src="docs/screenshots/wiki.png" alt="위키" /><p align="center"><sub>위키 · Noema 장기 기억(Cortex / Hippocampus)</sub></p></td>
  </tr>
</table>

## 주요 기능

| 모듈 | 기능 |
|---|---|
| **문서** | 바이너리 CRDT(Fugue/RGA 텍스트 + LWW 블록 트리 + Peritext 서식 Marks), 오프라인 초안과 재연결 시 병합, 수정 제안, 댓글, 버전 기록, DOCX / Markdown / HTML 가져오기·내보내기 |
| **스프레드시트** | 증분 DAG 수식 엔진(160개 이상 함수, 동적 배열, `LET` / `LAMBDA`), 공동 작업자 선택 영역 표시, XLSX / CSV / TSV 읽기·쓰기 |
| **Base** | 23가지 필드, 7가지 보기, 다단계 그룹화, 테이블 간 연결과 조회, CSV 가져오기·내보내기 |
| **슬라이드** | 레이아웃과 테마, 요소 편집, 발표자 페이지 넘김 실시간 따라가기, PPTX 가져오기와 SVG 렌더링 |
| **화이트보드와 마인드맵** | 무한 캔버스, 순서도와 스윔레인, 여러 레이아웃의 마인드맵, Mermaid / XMind / SVG 변환 |
| **OpenPencil 디자인** | 문서에 삽입한 `.op` 디자인 블록을 독립 Studio와 양방향 동기화. 자동 레이아웃, 접근성 Lint, HTML+Tailwind / React / CSS 변수 / ArkTS 내보내기, 디자인 생성·수정용 내장 AI 하네스 |
| **위키와 Noema** | 위키 공간. Noema 장기 기억(Cortex 레코드, Hippocampus 검토 대기열, PageIndex 카탈로그, BM25 + PageIndex + 그래프 3중 RRF 회상). 코드베이스를 LLM-Wiki와 코드 지식 그래프로 역생성 |
| **워크스페이스 AI** | 문서와 Noema 메모리를 근거로 한 128차원 RAG 질의응답, SSE 스트리밍, OpenAI / Anthropic 호환 멀티 프로바이더 라우팅 |
| **서버와 보안** | Axum 0.8 + SQLite WAL + Blob 저장소, PBKDF2 / TOTP MFA / PAT, DLP, 감사 로그, Prometheus 지표, SHA-256 검증 백업·복원 |
| **플랫폼** | macOS / Windows / Linux 네이티브 데스크톱, C-ABI FFI 기반 iOS / Android / HarmonyOS, `wasm32` + WebGPU/WebGL2 기반 웹 |

## 빠른 시작

### 1. 데스크톱 앱

```bash
# 내장 서버 + 로컬 SQLite 저장으로 바로 사용
cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data

# 또는 기존 서버에 연결(두 번째 창을 열어 실시간 협업을 체험)
cargo run --release -p openlark-desktop -- --server http://127.0.0.1:8080
```

### 2. 협업 서버

```bash
cargo run --release -p openlark-server -- --addr 127.0.0.1:8080 --data-file ./data/openlark.db

# 또는 Docker 사용(데이터는 /data/openlark.db 와 /data/blobs 에 저장)
docker compose up -d --build
```

### 3. CLI와 MCP 서버

단일 바이너리 `openlark` 하나로 로컬 파일 처리와 원격 서버의 모든 클라이언트 기능을 다룹니다:

```bash
cargo install --path crates/openlark-cli          # `openlark` 명령 설치

# 로컬 파일(서버 불필요)
openlark sheet inspect budget.xlsx --detail full
openlark doc convert spec.md --out spec.docx
openlark slides render deck.pptx --slide 0 --out slide0.svg
openlark design new --template arch --out arch.op
openlark design lint arch.op
openlark design code arch.op --target react

# 위키, Noema 메모리, 코드 지식 그래프
openlark wiki reverse . --out ./llm-wiki         # 코드베이스로 LLM-Wiki + 코드 지식 그래프 생성
openlark noema recall "동기화 프로토콜"           # BM25 + PageIndex + 그래프 RRF 회상

# 원격 서버(auth / workspace / drive / wiki / chat / collab / admin / ai)
export OPENLARK_SERVER=http://127.0.0.1:8080
openlark auth login --email you@example.com --password '…' --save
openlark drive list

# 백업과 복원
openlark backup --data-file ./data/openlark.db --out ./openlark-backup.tar.gz
openlark restore --data-file ./data/restored.db --archive ./openlark-backup.tar.gz

# AI 에이전트용 MCP JSON-RPC 2.0 서버
openlark mcp --transport stdio
openlark mcp --transport http --addr 127.0.0.1:8787
```

Claude Desktop, Cursor 등 MCP 클라이언트 설정 예시:

```json
{
  "mcpServers": {
    "openlark": { "command": "openlark", "args": ["mcp", "--transport", "stdio"] }
  }
}
```

### 4. TypeScript SDK(`@zseven-w/*`)

모든 SDK의 핵심 로직은 `crates/openlark-wasm`에서 컴파일한 Rust WASM이며 Node.js, 브라우저, 엣지 환경에서 실행됩니다:

```bash
npm install @zseven-w/sheet-sdk @zseven-w/openpencil-sdk
```

```ts
import { Workbook } from "@zseven-w/sheet-sdk";
import { OpenPencilDocument } from "@zseven-w/openpencil-sdk";

const wb = Workbook.fromCsv("Product,Units,Price\nPro,120,49\nTeam,25,299\n", "Q4");
const xlsx = await wb.toXlsxAsync();

const design = OpenPencilDocument.createStarter("ui-card");
console.log(design.lint());              // 접근성과 디자인 시스템 검사
const jsx = design.exportCode("react");  // React JSX 내보내기
```

| 계층 | 패키지 |
|---|---|
| 엔진 | `openlark-wasm` · `ooxml` · `collab` |
| 헤드리스 SDK | `doc-sdk` · `sheet-sdk` · `base-sdk` · `slides-sdk` · `whiteboard-sdk` · `openpencil-sdk` · `wiki-sdk` |
| UI | `render-gpu` · `doc-ui` · `sheet-ui` · `base-ui` · `slides-ui` · `whiteboard-ui` |

## 저장소 구조

```text
openlark/
├── crates/
│   ├── openlark-collab/    # 바이너리 CRDT(Fugue / LWW / Peritext), 와이어 프로토콜, 협업 테이블
│   ├── openlark-ooxml/     # C 의존성 없는 ZIP DEFLATE, XXE 안전 XML, XLSX/DOCX/PPTX/CSV/MD/HTML/XMind/Mermaid
│   ├── openlark-core/      # 수식·Base 엔진, OpenPencil 엔진, Noema 메모리, LLM-Wiki, RAG, 헤드리스 SDK
│   ├── openlark-wasm/      # @zseven-w/* TypeScript SDK를 구동하는 wasm-bindgen 바인딩
│   ├── openlark-server/    # Axum 백엔드: SQLite WAL, 인증과 보안, 4개 실시간 WS 허브, MCP
│   ├── openlark-cli/       # 단일 바이너리 `openlark` CLI와 MCP 서버
│   ├── openlark-ui/        # jian 기반 GPU UI: 블록 편집기, OpenPencil Studio, 위키
│   ├── openlark-desktop/   # macOS / Windows / Linux 데스크톱 앱
│   └── openlark-hosts/     # iOS / Android / HarmonyOS FFI와 WebAssembly 호스트
├── packages/               # @zseven-w/* TypeScript SDK 16종(pnpm workspace)
├── mobile/                 # iOS(XcodeGen + Swift/Metal), Android, HarmonyOS 프로젝트와 C 헤더
├── web/                    # WASM + WebGPU/WebGL2 웹 진입점
├── spec/                   # 협업 프로토콜과 CRDT 골든 벡터
├── deploy/                 # Helm 차트와 Kustomize 매니페스트
└── assets/brand/           # 브랜드 자산
```

## 실시간 협업 엔드포인트

| 엔드포인트 | 내용 |
|---|---|
| `/api/sync?protocol=3&docId=<id>` | 문서 CRDT: 오프라인 초안, fence ACK, `history_epoch` 단절 보호, 온라인 커서(Awareness), OpLog + 스냅샷 저장 |
| `/api/sheets/{id}/ws` | 셀 변경 브로드캐스트와 공동 작업자 선택 영역 |
| `/api/slides/{id}/ws` | 발표자 페이지 따라가기와 공동 작업자 커서 |
| `/api/bases/{id}/sync` | Base 레코드와 보기 변경 푸시 |

## 개발과 테스트

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p openlark-collab -p openlark-ooxml -p openlark-core -p openlark-wasm --target wasm32-unknown-unknown
cargo run -p openlark-cli -- bench            # 수식 1만 개 재계산 / XLSX 5만 행 읽기·쓰기 / Base 10만 건 쿼리

pnpm install && pnpm build:wasm && pnpm -r build && pnpm test   # TypeScript SDK
```

iOS 시뮬레이터 빌드:

```bash
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo build --release -p openlark-hosts --target aarch64-apple-ios-sim
cd mobile/ios && xcodegen generate
xcodebuild -project OpenLarkiOS.xcodeproj -scheme OpenLarkiOS -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build
```

## 기여하기

Issue와 Pull Request를 환영합니다. 제출 전에 `cargo fmt --all`, `cargo clippy`와 관련 테스트를 실행하고, 커밋 메시지는 [Conventional Commits](https://www.conventionalcommits.org/) 형식(예: `feat(openlark-ui): ...`)으로 작성해 주세요. UI 텍스트를 추가할 때는 중국어와 영어 i18n을 모두 추가해야 합니다.

## 라이선스

OpenLark는 구성 요소별 라이선스를 사용합니다. 전체 조항은 [LICENSE](LICENSE)를 참고하세요:

- **애플리케이션 부분**(`crates/`의 서버·클라이언트·호스트와 `mobile/`, `web/`, `deploy/` 등): 개인 및 비상업적 사용은 무료이며, 상업적 사용은 사전에 상업용 라이선스를 받아야 합니다.
- **SDK 부분**(`packages/*`와 `crates/openlark-collab`, `openlark-ooxml`, `openlark-wasm`): 개인과 상업적 사용 모두 무료입니다. 기업이 SDK를 수정하거나 2차 개발하는 경우 OpenLark SDK 기반임을 공개된 위치에 명시해야 합니다.
