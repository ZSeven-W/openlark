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
  <b>Deutsch</b> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.vi.md">Tiếng Việt</a>
</p>

<p align="center">
  <strong>Eine KI-native Office-Suite für die Zusammenarbeit, zu 100 % in reinem Rust</strong><br />
  Dokumente · Tabellen · Base · Präsentationen · Whiteboard &amp; Mindmap · OpenPencil-Designs · Wiki &amp; Noema-Gedächtnis
</p>

<p align="center">
  <a href="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml"><img src="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android%20%7C%20HarmonyOS%20%7C%20Web-blue" alt="Platforms" />
  <a href="https://www.npmjs.com/org/zseven-w"><img src="https://img.shields.io/badge/npm-%40zseven--w-cb3837?logo=npm" alt="npm @zseven-w" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-App%20dual%20%7C%20SDK%20free-green" alt="License" /></a>
</p>

---

OpenLark ist eine selbst hostbare Open-Source-Office-Suite für die Zusammenarbeit. Sie bringt ein eigenes binäres CRDT und vier Echtzeit-Kollaborations-Hubs mit, speichert Daten in eingebettetem SQLite (WAL) und rendert über das GPU-UI-Toolkit [jian](https://github.com/ZSeven-W/jian) (`wgpu` / `winit`) dieselbe native Oberfläche auf Desktop, Mobilgeräten und im Web. Dazu kommen eine CLI als einzelne Binärdatei, ein MCP-Server und 16 TypeScript-SDKs `@zseven-w/*` auf Basis von Rust-WebAssembly.

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="Startseite" /><p align="center"><sub>Startseite · zuletzt geöffnete Dateien und Schnellaktionen</sub></p></td>
    <td width="50%"><img src="docs/screenshots/doc.png" alt="Dokumente" /><p align="center"><sub>Dokumente · Änderungsvorschläge und eingebettetes OpenPencil-Design</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/sheet.png" alt="Tabellen" /><p align="center"><sub>Tabellen · inkrementelle Formel-Engine</sub></p></td>
    <td><img src="docs/screenshots/base.png" alt="Base" /><p align="center"><sub>Base · Felder, Ansichten und Gruppierung</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/slides.png" alt="Präsentationen" /><p align="center"><sub>Präsentationen · Layouts, Designs und Referentenmodus</sub></p></td>
    <td><img src="docs/screenshots/whiteboard.png" alt="Whiteboard" /><p align="center"><sub>Whiteboard &amp; Mindmap · Flussdiagramme, Mindmaps und Minikarte</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/design.png" alt="OpenPencil Studio" /><p align="center"><sub>OpenPencil Studio · Ebenen, Zeichenfläche und KI-Design</sub></p></td>
    <td><img src="docs/screenshots/wiki.png" alt="Wiki" /><p align="center"><sub>Wiki · Noema-Langzeitgedächtnis (Cortex / Hippocampus)</sub></p></td>
  </tr>
</table>

## Funktionen

| Modul | Fähigkeiten |
|---|---|
| **Dokumente** | Binäres CRDT (Fugue/RGA-Text + LWW-Blockbaum + Peritext-Rich-Text-Marks), Offline-Entwürfe mit Zusammenführung beim Wiederverbinden, Änderungsvorschläge, Kommentare, Versionsverlauf, Import und Export von DOCX / Markdown / HTML |
| **Tabellen** | Inkrementelle DAG-Formel-Engine (über 160 Funktionen, dynamische Arrays, `LET` / `LAMBDA`), Live-Auswahl der Mitbearbeitenden, Lesen und Schreiben von XLSX / CSV / TSV |
| **Base** | 23 Feldtypen, 7 Ansichtstypen, verschachtelte Gruppierung, tabellenübergreifende Verknüpfungen und Nachschlagefelder, CSV-Import und -Export |
| **Präsentationen** | Layouts und Designs, Elementbearbeitung, Live-Folgen des Referenten, PPTX-Import und SVG-Rendering |
| **Whiteboard &amp; Mindmap** | Unendliche Zeichenfläche, Flussdiagramme und Swimlanes, Mindmaps mit mehreren Layouts, Konvertierung Mermaid / XMind / SVG |
| **OpenPencil-Designs** | In Dokumente eingebettete `.op`-Designblöcke, bidirektional mit einem eigenständigen Studio synchronisiert; Auto-Layout, Barrierefreiheits-Lint, Export nach HTML+Tailwind / React / CSS-Variablen / ArkTS; integriertes KI-Harness zum Erzeugen und Überarbeiten von Designs |
| **Wiki &amp; Noema** | Wiki-Bereiche; Noema-Langzeitgedächtnis (Cortex-Einträge, Hippocampus-Prüfwarteschlange, PageIndex-Katalog, RRF-Abruf aus drei Quellen: BM25 + PageIndex + Graph); Reverse Engineering einer Codebasis zu einem LLM-Wiki und Code-Wissensgraphen |
| **Arbeitsbereich-KI** | 128-dimensionales RAG-Q&amp;A über Dokumente und Noema-Gedächtnis, SSE-Streaming, Multi-Provider-Routing kompatibel mit OpenAI / Anthropic |
| **Server &amp; Sicherheit** | Axum 0.8 + SQLite WAL + Blob-Speicher, PBKDF2 / TOTP-MFA / PATs, DLP, Audit-Logs, Prometheus-Metriken, per SHA-256 geprüfte Sicherung und Wiederherstellung |
| **Plattformen** | Nativer Desktop unter macOS / Windows / Linux; iOS / Android / HarmonyOS über C-ABI-FFI; Web über `wasm32` + WebGPU/WebGL2 |

## Schnellstart

### 1. Desktop-App

```bash
# Eingebetteter Server + lokale SQLite-Persistenz, sofort einsatzbereit
cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data

# Oder mit einem bestehenden Server verbinden (zweites Fenster öffnen, um Live-Zusammenarbeit zu testen)
cargo run --release -p openlark-desktop -- --server http://127.0.0.1:8080
```

### 2. Kollaborationsserver

```bash
cargo run --release -p openlark-server -- --addr 127.0.0.1:8080 --data-file ./data/openlark.db

# Oder mit Docker (Daten liegen in /data/openlark.db und /data/blobs)
docker compose up -d --build
```

### 3. CLI und MCP-Server

Die einzelne Binärdatei `openlark` deckt die Verarbeitung lokaler Dateien und alle Client-Funktionen eines entfernten Servers ab:

```bash
cargo install --path crates/openlark-cli          # installiert den Befehl `openlark`

# Lokale Dateien (kein Server nötig)
openlark sheet inspect budget.xlsx --detail full
openlark doc convert spec.md --out spec.docx
openlark slides render deck.pptx --slide 0 --out slide0.svg
openlark design new --template arch --out arch.op
openlark design lint arch.op
openlark design code arch.op --target react

# Wiki, Noema-Gedächtnis und Code-Wissensgraph
openlark wiki reverse . --out ./llm-wiki         # Codebasis in ein LLM-Wiki + Code-Wissensgraphen umwandeln
openlark noema recall "Sync-Protokoll"           # RRF-Abruf über BM25 + PageIndex + Graph

# Entfernter Server (auth / workspace / drive / wiki / chat / collab / admin / ai)
export OPENLARK_SERVER=http://127.0.0.1:8080
openlark auth login --email you@example.com --password '…' --save
openlark drive list

# Sicherung und Wiederherstellung
openlark backup --data-file ./data/openlark.db --out ./openlark-backup.tar.gz
openlark restore --data-file ./data/restored.db --archive ./openlark-backup.tar.gz

# MCP-JSON-RPC-2.0-Server für KI-Agenten
openlark mcp --transport stdio
openlark mcp --transport http --addr 127.0.0.1:8787
```

Konfiguration in einem MCP-Client wie Claude Desktop oder Cursor:

```json
{
  "mcpServers": {
    "openlark": { "command": "openlark", "args": ["mcp", "--transport", "stdio"] }
  }
}
```

### 4. TypeScript-SDKs (`@zseven-w/*`)

Die Kernlogik jedes SDK ist Rust, das aus `crates/openlark-wasm` zu WebAssembly kompiliert wird; sie läuft in Node.js, Browsern und Edge-Umgebungen:

```bash
npm install @zseven-w/sheet-sdk @zseven-w/openpencil-sdk
```

```ts
import { Workbook } from "@zseven-w/sheet-sdk";
import { OpenPencilDocument } from "@zseven-w/openpencil-sdk";

const wb = Workbook.fromCsv("Product,Units,Price\nPro,120,49\nTeam,25,299\n", "Q4");
const xlsx = await wb.toXlsxAsync();

const design = OpenPencilDocument.createStarter("ui-card");
console.log(design.lint());              // Prüfungen für Barrierefreiheit und Designsystem
const jsx = design.exportCode("react");  // Export als React-JSX
```

| Schicht | Pakete |
|---|---|
| Engines | `openlark-wasm` · `ooxml` · `collab` |
| Headless-SDKs | `doc-sdk` · `sheet-sdk` · `base-sdk` · `slides-sdk` · `whiteboard-sdk` · `openpencil-sdk` · `wiki-sdk` |
| UI | `render-gpu` · `doc-ui` · `sheet-ui` · `base-ui` · `slides-ui` · `whiteboard-ui` |

## Aufbau des Repositorys

```text
openlark/
├── crates/
│   ├── openlark-collab/    # Binäres CRDT (Fugue / LWW / Peritext), Wire-Protokoll, kollaborative Tabellen
│   ├── openlark-ooxml/     # ZIP DEFLATE ohne C-Abhängigkeiten, XXE-sicheres XML, XLSX/DOCX/PPTX/CSV/MD/HTML/XMind/Mermaid
│   ├── openlark-core/      # Formel- und Base-Engines, OpenPencil-Engine, Noema-Gedächtnis, LLM-Wiki, RAG, Headless-SDK
│   ├── openlark-wasm/      # wasm-bindgen-Bindings für die TypeScript-SDKs @zseven-w/*
│   ├── openlark-server/    # Axum-Backend: SQLite WAL, Authentifizierung und Sicherheit, 4 Echtzeit-WS-Hubs, MCP
│   ├── openlark-cli/       # CLI `openlark` als einzelne Binärdatei und MCP-Server
│   ├── openlark-ui/        # GPU-UI auf jian: Block-Editor, OpenPencil Studio, Wiki
│   ├── openlark-desktop/   # Desktop-App für macOS / Windows / Linux
│   └── openlark-hosts/     # FFI für iOS / Android / HarmonyOS und WebAssembly-Host
├── packages/               # 16 TypeScript-SDKs @zseven-w/* (pnpm-Workspace)
├── mobile/                 # Projekte für iOS (XcodeGen + Swift/Metal), Android und HarmonyOS, C-Header
├── web/                    # Web-Einstiegspunkt mit WASM + WebGPU/WebGL2
├── spec/                   # Kollaborationsprotokoll und CRDT-Referenzvektoren
├── deploy/                 # Helm-Chart und Kustomize-Manifeste
└── assets/brand/           # Marken-Assets
```

## Echtzeit-Kollaborationsendpunkte

| Endpunkt | Inhalt |
|---|---|
| `/api/sync?protocol=3&docId=<id>` | Dokument-CRDT: Offline-Entwürfe, Fence-ACKs, Schutz vor `history_epoch`-Lücken, Live-Cursor (Awareness), Persistenz von Oplog + Snapshots |
| `/api/sheets/{id}/ws` | Verteilung von Zelländerungen und Auswahl der Mitbearbeitenden |
| `/api/slides/{id}/ws` | Folgen des Referenten und Cursor der Mitbearbeitenden |
| `/api/bases/{id}/sync` | Push von Änderungen an Base-Datensätzen und -Ansichten |

## Entwicklung und Tests

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p openlark-collab -p openlark-ooxml -p openlark-core -p openlark-wasm --target wasm32-unknown-unknown
cargo run -p openlark-cli -- bench            # 10k Formelneuberechnungen / 50k XLSX-Zeilen / 100k Base-Abfragen

pnpm install && pnpm build:wasm && pnpm -r build && pnpm test   # TypeScript-SDKs
```

Build für den iOS-Simulator:

```bash
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo build --release -p openlark-hosts --target aarch64-apple-ios-sim
cd mobile/ios && xcodegen generate
xcodebuild -project OpenLarkiOS.xcodeproj -scheme OpenLarkiOS -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build
```

## Mitwirken

Issues und Pull Requests sind willkommen. Führe vor dem Einreichen `cargo fmt --all`, `cargo clippy` und die betroffenen Tests aus und schreibe Commit-Nachrichten im Format [Conventional Commits](https://www.conventionalcommits.org/) (zum Beispiel `feat(openlark-ui): ...`). Neue UI-Texte brauchen i18n-Einträge auf Chinesisch und Englisch.

## Lizenz

OpenLark verwendet eine komponentenweise Lizenz; die vollständigen Bedingungen stehen in [LICENSE](LICENSE):

- **Anwendung** (Server, Clients und Hosts in `crates/` sowie `mobile/`, `web/`, `deploy/` usw.): kostenlos für private und nicht-kommerzielle Nutzung; kommerzielle Nutzung erfordert eine vorab erworbene kommerzielle Lizenz.
- **SDKs** (`packages/*` sowie `crates/openlark-collab`, `openlark-ooxml`, `openlark-wasm`): kostenlos für private und kommerzielle Nutzung; Unternehmen, die die SDKs verändern oder darauf aufbauen, müssen öffentlich angeben, dass ihre Arbeit auf dem OpenLark SDK basiert.
