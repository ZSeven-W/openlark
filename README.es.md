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
  <b>Español</b> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.vi.md">Tiếng Việt</a>
</p>

<p align="center">
  <strong>Una suite ofimática colaborativa nativa de IA, 100 % en Rust puro</strong><br />
  Documentos · Hojas de cálculo · Base · Presentaciones · Pizarra y mapa mental · Diseños OpenPencil · Wiki y memoria Noema
</p>

<p align="center">
  <a href="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml"><img src="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android%20%7C%20HarmonyOS%20%7C%20Web-blue" alt="Platforms" />
  <a href="https://www.npmjs.com/org/zseven-w"><img src="https://img.shields.io/badge/npm-%40zseven--w-cb3837?logo=npm" alt="npm @zseven-w" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-App%20dual%20%7C%20SDK%20free-green" alt="License" /></a>
</p>

---

OpenLark es una suite ofimática colaborativa de código abierto que puedes alojar tú mismo. Incluye su propio CRDT binario y cuatro hubs de colaboración en tiempo real, guarda los datos en SQLite (WAL) integrado y dibuja la misma interfaz nativa en escritorio, móvil y web con el kit de UI por GPU [jian](https://github.com/ZSeven-W/jian) (`wgpu` / `winit`). También ofrece una CLI en un solo binario, un servidor MCP y 16 SDK de TypeScript `@zseven-w/*` impulsados por Rust WebAssembly.

## Capturas de pantalla

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="Inicio" /><p align="center"><sub>Inicio · archivos recientes y acciones rápidas</sub></p></td>
    <td width="50%"><img src="docs/screenshots/doc.png" alt="Documentos" /><p align="center"><sub>Documentos · sugerencias de edición y diseño OpenPencil incrustado</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/sheet.png" alt="Hojas de cálculo" /><p align="center"><sub>Hojas de cálculo · motor de fórmulas incremental</sub></p></td>
    <td><img src="docs/screenshots/base.png" alt="Base" /><p align="center"><sub>Base · campos, vistas y agrupación</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/slides.png" alt="Presentaciones" /><p align="center"><sub>Presentaciones · diseños, temas y modo presentador</sub></p></td>
    <td><img src="docs/screenshots/whiteboard.png" alt="Pizarra" /><p align="center"><sub>Pizarra y mapa mental · diagramas de flujo, mapas mentales y minimapa</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/design.png" alt="OpenPencil Studio" /><p align="center"><sub>OpenPencil Studio · capas, lienzo y diseño con IA</sub></p></td>
    <td><img src="docs/screenshots/wiki.png" alt="Wiki" /><p align="center"><sub>Wiki · memoria a largo plazo Noema (Cortex / Hippocampus)</sub></p></td>
  </tr>
</table>

## Funciones

| Módulo | Capacidades |
|---|---|
| **Documentos** | CRDT binario (texto Fugue/RGA + árbol de bloques LWW + marcas de texto enriquecido Peritext), borradores sin conexión que se fusionan al reconectar, sugerencias de edición, comentarios, historial de versiones, importación y exportación DOCX / Markdown / HTML |
| **Hojas de cálculo** | Motor de fórmulas DAG incremental (más de 160 funciones, matrices dinámicas, `LET` / `LAMBDA`), selecciones de colaboradores en vivo, lectura y escritura XLSX / CSV / TSV |
| **Base** | 23 tipos de campo, 7 tipos de vista, agrupación anidada, vínculos y búsquedas entre tablas, importación y exportación CSV |
| **Presentaciones** | Diseños y temas, edición de elementos, seguimiento en vivo del presentador, importación PPTX y renderizado SVG |
| **Pizarra y mapa mental** | Lienzo infinito, diagramas de flujo y carriles, mapas mentales con varios diseños, conversión Mermaid / XMind / SVG |
| **Diseños OpenPencil** | Bloques de diseño `.op` incrustados en documentos y sincronizados en ambos sentidos con un Studio independiente; diseño automático, lint de accesibilidad, exportación a HTML+Tailwind / React / variables CSS / ArkTS; arnés de IA integrado para generar y retocar diseños |
| **Wiki y Noema** | Espacios wiki; memoria a largo plazo Noema (registros Cortex, cola de revisión Hippocampus, catálogo PageIndex, recuperación RRF de tres fuentes: BM25 + PageIndex + grafo); ingeniería inversa de un código fuente en un LLM-Wiki y un grafo de conocimiento del código |
| **IA del espacio de trabajo** | Preguntas y respuestas RAG de 128 dimensiones sobre documentos y memoria Noema, streaming SSE, enrutamiento multiproveedor compatible con OpenAI / Anthropic |
| **Servidor y seguridad** | Axum 0.8 + SQLite WAL + almacenamiento de blobs, PBKDF2 / MFA TOTP / PAT, DLP, registros de auditoría, métricas Prometheus, copias de seguridad y restauración verificadas con SHA-256 |
| **Plataformas** | Escritorio nativo en macOS / Windows / Linux; iOS / Android / HarmonyOS mediante FFI C-ABI; web mediante `wasm32` + WebGPU/WebGL2 |

## Inicio rápido

### 1. Aplicación de escritorio

```bash
# Servidor integrado + persistencia SQLite local, listo para usar
cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data

# O conéctate a un servidor existente (abre una segunda ventana para probar la colaboración en vivo)
cargo run --release -p openlark-desktop -- --server http://127.0.0.1:8080
```

### 2. Servidor de colaboración

```bash
cargo run --release -p openlark-server -- --addr 127.0.0.1:8080 --data-file ./data/openlark.db

# O con Docker (los datos se guardan en /data/openlark.db y /data/blobs)
docker compose up -d --build
```

### 3. CLI y servidor MCP

El binario único `openlark` cubre el procesamiento de archivos locales y todas las funciones de cliente de un servidor remoto:

```bash
cargo install --path crates/openlark-cli          # instala el comando `openlark`

# Archivos locales (no requiere servidor)
openlark sheet inspect budget.xlsx --detail full
openlark doc convert spec.md --out spec.docx
openlark slides render deck.pptx --slide 0 --out slide0.svg
openlark design new --template arch --out arch.op
openlark design lint arch.op
openlark design code arch.op --target react

# Wiki, memoria Noema y grafo de conocimiento del código
openlark wiki reverse . --out ./llm-wiki         # convierte un código fuente en LLM-Wiki + grafo de conocimiento
openlark noema recall "protocolo de sincronización"   # recuperación RRF con BM25 + PageIndex + grafo

# Servidor remoto (auth / workspace / drive / wiki / chat / collab / admin / ai)
export OPENLARK_SERVER=http://127.0.0.1:8080
openlark auth login --email you@example.com --password '…' --save
openlark drive list

# Copia de seguridad y restauración
openlark backup --data-file ./data/openlark.db --out ./openlark-backup.tar.gz
openlark restore --data-file ./data/restored.db --archive ./openlark-backup.tar.gz

# Servidor MCP JSON-RPC 2.0 para agentes de IA
openlark mcp --transport stdio
openlark mcp --transport http --addr 127.0.0.1:8787
```

Configuración en un cliente MCP como Claude Desktop o Cursor:

```json
{
  "mcpServers": {
    "openlark": { "command": "openlark", "args": ["mcp", "--transport", "stdio"] }
  }
}
```

### 4. SDK de TypeScript (`@zseven-w/*`)

La lógica central de cada SDK es Rust compilado a WebAssembly desde `crates/openlark-wasm`, y se ejecuta en Node.js, navegadores y entornos edge:

```bash
npm install @zseven-w/sheet-sdk @zseven-w/openpencil-sdk
```

```ts
import { Workbook } from "@zseven-w/sheet-sdk";
import { OpenPencilDocument } from "@zseven-w/openpencil-sdk";

const wb = Workbook.fromCsv("Product,Units,Price\nPro,120,49\nTeam,25,299\n", "Q4");
const xlsx = await wb.toXlsxAsync();

const design = OpenPencilDocument.createStarter("ui-card");
console.log(design.lint());              // comprobaciones de accesibilidad y sistema de diseño
const jsx = design.exportCode("react");  // exportar a React JSX
```

| Capa | Paquetes |
|---|---|
| Motores | `openlark-wasm` · `ooxml` · `collab` |
| SDK headless | `doc-sdk` · `sheet-sdk` · `base-sdk` · `slides-sdk` · `whiteboard-sdk` · `openpencil-sdk` · `wiki-sdk` |
| UI | `render-gpu` · `doc-ui` · `sheet-ui` · `base-ui` · `slides-ui` · `whiteboard-ui` |

## Estructura del repositorio

```text
openlark/
├── crates/
│   ├── openlark-collab/    # CRDT binario (Fugue / LWW / Peritext), protocolo de red, tablas colaborativas
│   ├── openlark-ooxml/     # ZIP DEFLATE sin dependencias de C, XML seguro frente a XXE, XLSX/DOCX/PPTX/CSV/MD/HTML/XMind/Mermaid
│   ├── openlark-core/      # Motores de fórmulas y Base, motor OpenPencil, memoria Noema, LLM-Wiki, RAG, SDK headless
│   ├── openlark-wasm/      # Enlaces wasm-bindgen que impulsan los SDK de TypeScript @zseven-w/*
│   ├── openlark-server/    # Backend Axum: SQLite WAL, autenticación y seguridad, 4 hubs WS en tiempo real, MCP
│   ├── openlark-cli/       # CLI `openlark` en un solo binario y servidor MCP
│   ├── openlark-ui/        # UI por GPU sobre jian: editor de bloques, OpenPencil Studio, wiki
│   ├── openlark-desktop/   # Aplicación de escritorio para macOS / Windows / Linux
│   └── openlark-hosts/     # FFI para iOS / Android / HarmonyOS y host WebAssembly
├── packages/               # 16 SDK de TypeScript @zseven-w/* (espacio de trabajo pnpm)
├── mobile/                 # Proyectos iOS (XcodeGen + Swift/Metal), Android y HarmonyOS, cabeceras C
├── web/                    # Punto de entrada web con WASM + WebGPU/WebGL2
├── spec/                   # Protocolo de colaboración y vectores de referencia CRDT
├── deploy/                 # Chart de Helm y manifiestos de Kustomize
└── assets/brand/           # Recursos de marca
```

## Endpoints de colaboración en tiempo real

| Endpoint | Contenido |
|---|---|
| `/api/sync?protocol=3&docId=<id>` | CRDT de documentos: borradores sin conexión, ACK de barrera, protección ante saltos de `history_epoch`, cursores en vivo (awareness), persistencia de oplog + instantáneas |
| `/api/sheets/{id}/ws` | Difusión de cambios de celdas y selecciones de colaboradores |
| `/api/slides/{id}/ws` | Seguimiento del presentador y cursores de colaboradores |
| `/api/bases/{id}/sync` | Envío de cambios de registros y vistas de Base |

## Desarrollo y pruebas

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p openlark-collab -p openlark-ooxml -p openlark-core -p openlark-wasm --target wasm32-unknown-unknown
cargo run -p openlark-cli -- bench            # 10k recálculos de fórmulas / 50k filas XLSX / 100k consultas Base

pnpm install && pnpm build:wasm && pnpm -r build && pnpm test   # SDK de TypeScript
```

Compilación para el simulador de iOS:

```bash
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo build --release -p openlark-hosts --target aarch64-apple-ios-sim
cd mobile/ios && xcodegen generate
xcodebuild -project OpenLarkiOS.xcodeproj -scheme OpenLarkiOS -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build
```

## Contribuir

Las issues y pull requests son bienvenidas. Antes de enviar, ejecuta `cargo fmt --all`, `cargo clippy` y las pruebas afectadas, y escribe los mensajes de commit en formato [Conventional Commits](https://www.conventionalcommits.org/) (por ejemplo `feat(openlark-ui): ...`). Todo texto nuevo de la interfaz necesita entradas i18n en chino e inglés.

## Licencia

OpenLark usa una licencia por componente; consulta [LICENSE](LICENSE) para los términos completos:

- **Aplicación** (servidor, clientes y hosts en `crates/`, además de `mobile/`, `web/`, `deploy/`, etc.): gratuita para uso personal y no comercial; el uso comercial requiere obtener antes una licencia comercial.
- **SDK** (`packages/*` y `crates/openlark-collab`, `openlark-ooxml`, `openlark-wasm`): gratuitos para uso personal y comercial; las empresas que modifiquen los SDK o desarrollen sobre ellos deben indicar públicamente que su trabajo se basa en el SDK de OpenLark.
