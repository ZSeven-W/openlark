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
  <b>Русский</b> ·
  <a href="README.vi.md">Tiếng Việt</a>
</p>

<p align="center">
  <strong>Офисный пакет для совместной работы с нативным ИИ, на 100 % написанный на чистом Rust</strong><br />
  Документы · Таблицы · Base · Презентации · Доска и интеллект-карты · Макеты OpenPencil · Вики и память Noema
</p>

<p align="center">
  <a href="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml"><img src="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android%20%7C%20HarmonyOS%20%7C%20Web-blue" alt="Platforms" />
  <a href="https://www.npmjs.com/org/zseven-w"><img src="https://img.shields.io/badge/npm-%40zseven--w-cb3837?logo=npm" alt="npm @zseven-w" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-App%20dual%20%7C%20SDK%20free-green" alt="License" /></a>
</p>

---

OpenLark — офисный пакет для совместной работы с открытым исходным кодом, который можно развернуть на своём сервере. В нём собственный бинарный CRDT и четыре хаба совместной работы в реальном времени, данные хранятся во встроенной SQLite (WAL), а один и тот же нативный интерфейс отрисовывается на компьютере, мобильных устройствах и в вебе с помощью GPU-инструментария [jian](https://github.com/ZSeven-W/jian) (`wgpu` / `winit`). Также есть CLI в одном бинарном файле, MCP-сервер и 16 TypeScript SDK `@zseven-w/*` на основе Rust WebAssembly.

## Скриншоты

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="Главная" /><p align="center"><sub>Главная · недавние файлы и быстрые действия</sub></p></td>
    <td width="50%"><img src="docs/screenshots/doc.png" alt="Документы" /><p align="center"><sub>Документы · предложения правок и встроенный макет OpenPencil</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/sheet.png" alt="Таблицы" /><p align="center"><sub>Таблицы · инкрементальный движок формул</sub></p></td>
    <td><img src="docs/screenshots/base.png" alt="Base" /><p align="center"><sub>Base · поля, представления и группировка</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/slides.png" alt="Презентации" /><p align="center"><sub>Презентации · макеты, темы и режим докладчика</sub></p></td>
    <td><img src="docs/screenshots/whiteboard.png" alt="Доска" /><p align="center"><sub>Доска и интеллект-карты · блок-схемы, интеллект-карты и мини-карта</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/design.png" alt="OpenPencil Studio" /><p align="center"><sub>OpenPencil Studio · слои, холст и дизайн с ИИ</sub></p></td>
    <td><img src="docs/screenshots/wiki.png" alt="Вики" /><p align="center"><sub>Вики · долговременная память Noema (Cortex / Hippocampus)</sub></p></td>
  </tr>
</table>

## Возможности

| Модуль | Возможности |
|---|---|
| **Документы** | Бинарный CRDT (текст Fugue/RGA + дерево блоков LWW + разметка форматированного текста Peritext), офлайн-черновики со слиянием при переподключении, предложения правок, комментарии, история версий, импорт и экспорт DOCX / Markdown / HTML |
| **Таблицы** | Инкрементальный движок формул на DAG (более 160 функций, динамические массивы, `LET` / `LAMBDA`), выделения соавторов в реальном времени, чтение и запись XLSX / CSV / TSV |
| **Base** | 23 типа полей, 7 типов представлений, вложенная группировка, связи и подстановки между таблицами, импорт и экспорт CSV |
| **Презентации** | Макеты и темы, редактирование элементов, синхронное следование за докладчиком, импорт PPTX и отрисовка в SVG |
| **Доска и интеллект-карты** | Бесконечный холст, блок-схемы и дорожки, интеллект-карты с разными раскладками, преобразование Mermaid / XMind / SVG |
| **Макеты OpenPencil** | Блоки дизайна `.op` внутри документов с двусторонней синхронизацией с отдельным Studio; автораскладка, проверка доступности, экспорт в HTML+Tailwind / React / CSS-переменные / ArkTS; встроенный ИИ-модуль для создания и доработки макетов |
| **Вики и Noema** | Пространства вики; долговременная память Noema (записи Cortex, очередь проверки Hippocampus, каталог PageIndex, RRF-поиск по трём источникам: BM25 + PageIndex + граф); обратное построение LLM-Wiki и графа знаний по исходному коду |
| **ИИ рабочего пространства** | Вопросы и ответы на основе RAG (128 измерений) по документам и памяти Noema, потоковая выдача SSE, маршрутизация между провайдерами, совместимая с OpenAI / Anthropic |
| **Сервер и безопасность** | Axum 0.8 + SQLite WAL + хранилище blob, PBKDF2 / TOTP MFA / PAT, DLP, журналы аудита, метрики Prometheus, резервное копирование и восстановление с проверкой SHA-256 |
| **Платформы** | Нативный десктоп на macOS / Windows / Linux; iOS / Android / HarmonyOS через C-ABI FFI; веб через `wasm32` + WebGPU/WebGL2 |

## Быстрый старт

### 1. Настольное приложение

```bash
# Встроенный сервер + локальное хранение в SQLite, сразу готово к работе
cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data

# Или подключение к существующему серверу (откройте второе окно, чтобы проверить совместную работу)
cargo run --release -p openlark-desktop -- --server http://127.0.0.1:8080
```

### 2. Сервер совместной работы

```bash
cargo run --release -p openlark-server -- --addr 127.0.0.1:8080 --data-file ./data/openlark.db

# Или через Docker (данные хранятся в /data/openlark.db и /data/blobs)
docker compose up -d --build
```

### 3. CLI и MCP-сервер

Один бинарный файл `openlark` покрывает обработку локальных файлов и все клиентские функции удалённого сервера:

```bash
cargo install --path crates/openlark-cli          # устанавливает команду `openlark`

# Локальные файлы (сервер не нужен)
openlark sheet inspect budget.xlsx --detail full
openlark doc convert spec.md --out spec.docx
openlark slides render deck.pptx --slide 0 --out slide0.svg
openlark design new --template arch --out arch.op
openlark design lint arch.op
openlark design code arch.op --target react

# Вики, память Noema и граф знаний кода
openlark wiki reverse . --out ./llm-wiki         # построить LLM-Wiki + граф знаний по исходному коду
openlark noema recall "протокол синхронизации"   # RRF-поиск по BM25 + PageIndex + графу

# Удалённый сервер (auth / workspace / drive / wiki / chat / collab / admin / ai)
export OPENLARK_SERVER=http://127.0.0.1:8080
openlark auth login --email you@example.com --password '…' --save
openlark drive list

# Резервное копирование и восстановление
openlark backup --data-file ./data/openlark.db --out ./openlark-backup.tar.gz
openlark restore --data-file ./data/restored.db --archive ./openlark-backup.tar.gz

# MCP-сервер JSON-RPC 2.0 для ИИ-агентов
openlark mcp --transport stdio
openlark mcp --transport http --addr 127.0.0.1:8787
```

Настройка в MCP-клиенте, например Claude Desktop или Cursor:

```json
{
  "mcpServers": {
    "openlark": { "command": "openlark", "args": ["mcp", "--transport", "stdio"] }
  }
}
```

### 4. TypeScript SDK (`@zseven-w/*`)

Основная логика каждого SDK — это Rust, скомпилированный в WebAssembly из `crates/openlark-wasm`; он работает в Node.js, браузерах и edge-средах:

```bash
npm install @zseven-w/sheet-sdk @zseven-w/openpencil-sdk
```

```ts
import { Workbook } from "@zseven-w/sheet-sdk";
import { OpenPencilDocument } from "@zseven-w/openpencil-sdk";

const wb = Workbook.fromCsv("Product,Units,Price\nPro,120,49\nTeam,25,299\n", "Q4");
const xlsx = await wb.toXlsxAsync();

const design = OpenPencilDocument.createStarter("ui-card");
console.log(design.lint());              // проверки доступности и дизайн-системы
const jsx = design.exportCode("react");  // экспорт в React JSX
```

| Уровень | Пакеты |
|---|---|
| Движки | `openlark-wasm` · `ooxml` · `collab` |
| Headless SDK | `doc-sdk` · `sheet-sdk` · `base-sdk` · `slides-sdk` · `whiteboard-sdk` · `openpencil-sdk` · `wiki-sdk` |
| UI | `render-gpu` · `doc-ui` · `sheet-ui` · `base-ui` · `slides-ui` · `whiteboard-ui` |

## Структура репозитория

```text
openlark/
├── crates/
│   ├── openlark-collab/    # Бинарный CRDT (Fugue / LWW / Peritext), сетевой протокол, совместные таблицы
│   ├── openlark-ooxml/     # ZIP DEFLATE без зависимостей на C, XML с защитой от XXE, XLSX/DOCX/PPTX/CSV/MD/HTML/XMind/Mermaid
│   ├── openlark-core/      # Движки формул и Base, движок OpenPencil, память Noema, LLM-Wiki, RAG, headless SDK
│   ├── openlark-wasm/      # Привязки wasm-bindgen для TypeScript SDK @zseven-w/*
│   ├── openlark-server/    # Бэкенд на Axum: SQLite WAL, аутентификация и безопасность, 4 хаба WS реального времени, MCP
│   ├── openlark-cli/       # CLI `openlark` в одном бинарном файле и MCP-сервер
│   ├── openlark-ui/        # GPU-интерфейс на jian: блочный редактор, OpenPencil Studio, вики
│   ├── openlark-desktop/   # Настольное приложение для macOS / Windows / Linux
│   └── openlark-hosts/     # FFI для iOS / Android / HarmonyOS и хост WebAssembly
├── packages/               # 16 TypeScript SDK @zseven-w/* (рабочее пространство pnpm)
├── mobile/                 # Проекты iOS (XcodeGen + Swift/Metal), Android и HarmonyOS, заголовки C
├── web/                    # Веб-точка входа с WASM + WebGPU/WebGL2
├── spec/                   # Протокол совместной работы и эталонные векторы CRDT
├── deploy/                 # Helm-чарт и манифесты Kustomize
└── assets/brand/           # Фирменные материалы
```

## Эндпоинты совместной работы в реальном времени

| Эндпоинт | Что передаётся |
|---|---|
| `/api/sync?protocol=3&docId=<id>` | CRDT документов: офлайн-черновики, fence ACK, защита от разрывов `history_epoch`, курсоры в сети (awareness), хранение oplog и снимков |
| `/api/sheets/{id}/ws` | Рассылка изменений ячеек и выделения соавторов |
| `/api/slides/{id}/ws` | Следование за докладчиком и курсоры соавторов |
| `/api/bases/{id}/sync` | Отправка изменений записей и представлений Base |

## Разработка и тесты

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p openlark-collab -p openlark-ooxml -p openlark-core -p openlark-wasm --target wasm32-unknown-unknown
cargo run -p openlark-cli -- bench            # 10k пересчётов формул / 50k строк XLSX / 100k запросов к Base

pnpm install && pnpm build:wasm && pnpm -r build && pnpm test   # TypeScript SDK
```

Сборка для симулятора iOS:

```bash
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo build --release -p openlark-hosts --target aarch64-apple-ios-sim
cd mobile/ios && xcodegen generate
xcodebuild -project OpenLarkiOS.xcodeproj -scheme OpenLarkiOS -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build
```

## Участие в разработке

Issues и pull requests приветствуются. Перед отправкой запустите `cargo fmt --all`, `cargo clippy` и связанные тесты, а сообщения коммитов пишите в формате [Conventional Commits](https://www.conventionalcommits.org/) (например, `feat(openlark-ui): ...`). Для нового текста интерфейса нужны записи i18n на китайском и английском.

## Лицензия

OpenLark использует лицензию по компонентам; полный текст — в [LICENSE](LICENSE):

- **Приложение** (сервер, клиенты и хосты в `crates/`, а также `mobile/`, `web/`, `deploy/` и т. д.): бесплатно для личного и некоммерческого использования; для коммерческого использования нужно заранее получить коммерческую лицензию.
- **SDK** (`packages/*` и `crates/openlark-collab`, `openlark-ooxml`, `openlark-wasm`): бесплатно для личного и коммерческого использования; компании, которые изменяют SDK или строят на них свои продукты, должны публично указать, что их работа основана на OpenLark SDK.
