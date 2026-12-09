<p align="center">
  <img src="assets/brand/openlark-lockup.svg" width="280" alt="OpenLark" />
</p>

<p align="center">
  <a href="README.md">简体中文</a> ·
  <a href="README.en.md">English</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.ko.md">한국어</a> ·
  <b>Français</b> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.vi.md">Tiếng Việt</a>
</p>

<p align="center">
  <strong>Une suite bureautique collaborative native IA, 100 % en Rust pur</strong><br />
  Documents · Tableurs · Base · Présentations · Tableau blanc &amp; carte mentale · Maquettes OpenPencil · Wiki &amp; mémoire Noema
</p>

<p align="center">
  <a href="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml"><img src="https://github.com/ZSeven-W/openlark/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android%20%7C%20HarmonyOS%20%7C%20Web-blue" alt="Platforms" />
  <a href="https://www.npmjs.com/org/zseven-w"><img src="https://img.shields.io/badge/npm-%40zseven--w-cb3837?logo=npm" alt="npm @zseven-w" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-App%20dual%20%7C%20SDK%20free-green" alt="License" /></a>
</p>

---

OpenLark est une suite bureautique collaborative open source, auto-hébergeable. Elle embarque son propre CRDT binaire et quatre hubs de collaboration en temps réel, persiste ses données dans SQLite (WAL) intégré et affiche la même interface native sur ordinateur, mobile et web grâce à la boîte à outils GPU [jian](https://github.com/ZSeven-W/jian) (`wgpu` / `winit`). Elle fournit aussi une CLI en binaire unique, un serveur MCP et 16 SDK TypeScript `@zseven-w/*` propulsés par Rust WebAssembly.

## Captures d'écran

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="Accueil" /><p align="center"><sub>Accueil · fichiers récents et actions rapides</sub></p></td>
    <td width="50%"><img src="docs/screenshots/doc.png" alt="Documents" /><p align="center"><sub>Documents · suggestions de modification et maquette OpenPencil intégrée</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/sheet.png" alt="Tableurs" /><p align="center"><sub>Tableurs · moteur de formules incrémental</sub></p></td>
    <td><img src="docs/screenshots/base.png" alt="Base" /><p align="center"><sub>Base · champs, vues et regroupements</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/slides.png" alt="Présentations" /><p align="center"><sub>Présentations · mises en page, thèmes et mode présentateur</sub></p></td>
    <td><img src="docs/screenshots/whiteboard.png" alt="Tableau blanc" /><p align="center"><sub>Tableau blanc &amp; carte mentale · organigrammes, cartes mentales et mini-carte</sub></p></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/design.png" alt="OpenPencil Studio" /><p align="center"><sub>OpenPencil Studio · calques, canevas et design par IA</sub></p></td>
    <td><img src="docs/screenshots/wiki.png" alt="Wiki" /><p align="center"><sub>Wiki · mémoire à long terme Noema (Cortex / Hippocampus)</sub></p></td>
  </tr>
</table>

## Fonctionnalités

| Module | Capacités |
|---|---|
| **Documents** | CRDT binaire (texte Fugue/RGA + arbre de blocs LWW + marques de texte riche Peritext), brouillons hors ligne fusionnés à la reconnexion, suggestions de modification, commentaires, historique des versions, import et export DOCX / Markdown / HTML |
| **Tableurs** | Moteur de formules DAG incrémental (plus de 160 fonctions, tableaux dynamiques, `LET` / `LAMBDA`), sélections des collaborateurs en direct, lecture et écriture XLSX / CSV / TSV |
| **Base** | 23 types de champs, 7 types de vues, regroupements imbriqués, liens et recherches entre tables, import et export CSV |
| **Présentations** | Mises en page et thèmes, édition des éléments, suivi en direct du présentateur, import PPTX et rendu SVG |
| **Tableau blanc &amp; carte mentale** | Canevas infini, organigrammes et couloirs, cartes mentales multi-dispositions, conversion Mermaid / XMind / SVG |
| **Maquettes OpenPencil** | Blocs de design `.op` intégrés aux documents et synchronisés dans les deux sens avec un Studio autonome ; mise en page automatique, lint d'accessibilité, export HTML+Tailwind / React / variables CSS / ArkTS ; harnais IA intégré pour générer et retoucher les maquettes |
| **Wiki &amp; Noema** | Espaces wiki ; mémoire à long terme Noema (enregistrements Cortex, file de relecture Hippocampus, catalogue PageIndex, rappel RRF à trois sources BM25 + PageIndex + graphe) ; rétro-ingénierie d'une base de code en LLM-Wiki et graphe de connaissances du code |
| **IA de l'espace de travail** | Questions-réponses RAG à 128 dimensions sur les documents et la mémoire Noema, streaming SSE, routage multi-fournisseurs compatible OpenAI / Anthropic |
| **Serveur &amp; sécurité** | Axum 0.8 + SQLite WAL + stockage de blobs, PBKDF2 / MFA TOTP / PAT, DLP, journaux d'audit, métriques Prometheus, sauvegarde et restauration vérifiées par SHA-256 |
| **Plateformes** | Bureau natif macOS / Windows / Linux ; iOS / Android / HarmonyOS via FFI C-ABI ; web via `wasm32` + WebGPU/WebGL2 |

## Démarrage rapide

### 1. Application de bureau

```bash
# Serveur intégré + persistance SQLite locale, prêt à l'emploi
cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data

# Ou connexion à un serveur existant (ouvrez une deuxième fenêtre pour tester la collaboration en direct)
cargo run --release -p openlark-desktop -- --server http://127.0.0.1:8080
```

### 2. Serveur de collaboration

```bash
cargo run --release -p openlark-server -- --addr 127.0.0.1:8080 --data-file ./data/openlark.db

# Ou avec Docker (données persistées dans /data/openlark.db et /data/blobs)
docker compose up -d --build
```

### 3. CLI et serveur MCP

Le binaire unique `openlark` couvre le traitement des fichiers locaux et toutes les fonctions client d'un serveur distant :

```bash
cargo install --path crates/openlark-cli          # installe la commande `openlark`

# Fichiers locaux (aucun serveur requis)
openlark sheet inspect budget.xlsx --detail full
openlark doc convert spec.md --out spec.docx
openlark slides render deck.pptx --slide 0 --out slide0.svg
openlark design new --template arch --out arch.op
openlark design lint arch.op
openlark design code arch.op --target react

# Wiki, mémoire Noema et graphe de connaissances du code
openlark wiki reverse . --out ./llm-wiki         # transforme une base de code en LLM-Wiki + graphe de connaissances
openlark noema recall "protocole de synchronisation"   # rappel RRF BM25 + PageIndex + graphe

# Serveur distant (auth / workspace / drive / wiki / chat / collab / admin / ai)
export OPENLARK_SERVER=http://127.0.0.1:8080
openlark auth login --email you@example.com --password '…' --save
openlark drive list

# Sauvegarde et restauration
openlark backup --data-file ./data/openlark.db --out ./openlark-backup.tar.gz
openlark restore --data-file ./data/restored.db --archive ./openlark-backup.tar.gz

# Serveur MCP JSON-RPC 2.0 pour les agents IA
openlark mcp --transport stdio
openlark mcp --transport http --addr 127.0.0.1:8787
```

Configuration dans un client MCP comme Claude Desktop ou Cursor :

```json
{
  "mcpServers": {
    "openlark": { "command": "openlark", "args": ["mcp", "--transport", "stdio"] }
  }
}
```

### 4. SDK TypeScript (`@zseven-w/*`)

La logique centrale de chaque SDK est du Rust compilé en WebAssembly depuis `crates/openlark-wasm` ; elle s'exécute dans Node.js, les navigateurs et les environnements edge :

```bash
npm install @zseven-w/sheet-sdk @zseven-w/openpencil-sdk
```

```ts
import { Workbook } from "@zseven-w/sheet-sdk";
import { OpenPencilDocument } from "@zseven-w/openpencil-sdk";

const wb = Workbook.fromCsv("Product,Units,Price\nPro,120,49\nTeam,25,299\n", "Q4");
const xlsx = await wb.toXlsxAsync();

const design = OpenPencilDocument.createStarter("ui-card");
console.log(design.lint());              // contrôles d'accessibilité et de design system
const jsx = design.exportCode("react");  // export en React JSX
```

| Couche | Paquets |
|---|---|
| Moteurs | `openlark-wasm` · `ooxml` · `collab` |
| SDK headless | `doc-sdk` · `sheet-sdk` · `base-sdk` · `slides-sdk` · `whiteboard-sdk` · `openpencil-sdk` · `wiki-sdk` |
| UI | `render-gpu` · `doc-ui` · `sheet-ui` · `base-ui` · `slides-ui` · `whiteboard-ui` |

## Organisation du dépôt

```text
openlark/
├── crates/
│   ├── openlark-collab/    # CRDT binaire (Fugue / LWW / Peritext), protocole filaire, tables collaboratives
│   ├── openlark-ooxml/     # ZIP DEFLATE sans dépendance C, XML protégé contre XXE, XLSX/DOCX/PPTX/CSV/MD/HTML/XMind/Mermaid
│   ├── openlark-core/      # Moteurs de formules et Base, moteur OpenPencil, mémoire Noema, LLM-Wiki, RAG, SDK headless
│   ├── openlark-wasm/      # Liaisons wasm-bindgen qui alimentent les SDK TypeScript @zseven-w/*
│   ├── openlark-server/    # Backend Axum : SQLite WAL, authentification et sécurité, 4 hubs WS temps réel, MCP
│   ├── openlark-cli/       # CLI `openlark` en binaire unique et serveur MCP
│   ├── openlark-ui/        # UI GPU sur jian : éditeur de blocs, OpenPencil Studio, wiki
│   ├── openlark-desktop/   # Application de bureau macOS / Windows / Linux
│   └── openlark-hosts/     # FFI iOS / Android / HarmonyOS et hôte WebAssembly
├── packages/               # 16 SDK TypeScript @zseven-w/* (espace de travail pnpm)
├── mobile/                 # Projets iOS (XcodeGen + Swift/Metal), Android et HarmonyOS, en-têtes C
├── web/                    # Point d'entrée web WASM + WebGPU/WebGL2
├── spec/                   # Protocole de collaboration et vecteurs de référence CRDT
├── deploy/                 # Chart Helm et manifestes Kustomize
└── assets/brand/           # Ressources de marque
```

## Points d'accès de collaboration en temps réel

| Point d'accès | Contenu |
|---|---|
| `/api/sync?protocol=3&docId=<id>` | CRDT des documents : brouillons hors ligne, ACK de barrière, protection des ruptures `history_epoch`, curseurs en direct (awareness), persistance oplog + instantanés |
| `/api/sheets/{id}/ws` | Diffusion des modifications de cellules et sélections des collaborateurs |
| `/api/slides/{id}/ws` | Suivi du présentateur et curseurs des collaborateurs |
| `/api/bases/{id}/sync` | Envoi des modifications d'enregistrements et de vues Base |

## Développement et tests

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p openlark-collab -p openlark-ooxml -p openlark-core -p openlark-wasm --target wasm32-unknown-unknown
cargo run -p openlark-cli -- bench            # 10k recalculs de formules / 50k lignes XLSX / 100k requêtes Base

pnpm install && pnpm build:wasm && pnpm -r build && pnpm test   # SDK TypeScript
```

Compilation pour le simulateur iOS :

```bash
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
cargo build --release -p openlark-hosts --target aarch64-apple-ios-sim
cd mobile/ios && xcodegen generate
xcodebuild -project OpenLarkiOS.xcodeproj -scheme OpenLarkiOS -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' build
```

## Contribuer

Les issues et pull requests sont les bienvenues. Avant de soumettre, lancez `cargo fmt --all`, `cargo clippy` et les tests concernés, et rédigez vos messages de commit au format [Conventional Commits](https://www.conventionalcommits.org/) (par exemple `feat(openlark-ui): ...`). Tout nouveau texte d'interface doit avoir ses entrées i18n en chinois et en anglais.

## Licence

OpenLark utilise une licence par composant ; consultez [LICENSE](LICENSE) pour les conditions complètes :

- **Application** (serveur, clients et hôtes dans `crates/`, ainsi que `mobile/`, `web/`, `deploy/`, etc.) : gratuite pour un usage personnel et non commercial ; tout usage commercial nécessite une licence commerciale obtenue au préalable.
- **SDK** (`packages/*` et `crates/openlark-collab`, `openlark-ooxml`, `openlark-wasm`) : gratuits pour un usage personnel et commercial ; les entreprises qui modifient les SDK ou bâtissent dessus doivent indiquer publiquement que leur travail est basé sur le SDK OpenLark.
