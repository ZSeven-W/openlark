# RFC-001：Jiange Lightweight AI-Native Office SDK 架构与 API 设计规范

> **状态**：Approved（已评审通过，Phase 1 实施中）  
> **目标版本**：`0.2.0`（Headless AI-Native 稳定基线）→ `1.0.0`（含独立 WebGPU/WebGL2 + 虚拟列表 UI 包与 Go MCP/CLI）  
> **参考仓库基线**：`ZSeven-W/jiange`（当前 `packages/*` 内部 `0.1.0`）

---

## 1. 定位与核心设计目标

### 1.1 为什么不走 Univer 的路线

Univer 的设计重心是“在浏览器中以 Canvas 2D 完整复刻桌面 Office”，这导致它必然依赖庞大的 `redi` DI 容器、数百个版本强绑定的插件包、重型 Canvas 2D 渲染引擎，以及商用服务端交换/协同模块。在 **AI Agent 自动化、轻量 Web 集成、按需引入单品类能力** 等场景下，其包体、接入复杂度与运行负担过重。

Jiange SDK 走一条明确错位、更具现代工程优势的路线：

> **极轻（Lightweight） · 单包独立安装（Zero-Bloat Modular） · 原生面向 AI（AI-Native First） · 零 Canvas 2D 的 WebGPU/WebGL2 + 虚拟列表高性能渲染**

### 1.2 五条架构铁律（Hard Invariants）

1. **Headless 层零第三方运行时依赖**：所有 Headless SDK（`packages/*-sdk`、`collab`、`ooxml`）纯 ES2022 TypeScript，不依赖 React、不依赖 DOM、不引入 DI 容器，可在 Browser / Node.js 18+ / Deno / Bun / Edge / Web Worker 同构运行。
2. **业务 SDK 互相零依赖、可单包独立安装**：各业务 SDK 仅共享极小的 `@zseven-w/ooxml`（压缩与安全 XML，目标 `< 10 KB` gzip），彼此之间**禁止交叉依赖**（立即解除 `@zseven-w/doc-sdk` 对 `@zseven-w/whiteboard-sdk` 的强依赖）。
3. **AI-Native 是一等公民而非外挂层**：每个独立 SDK 内置统一的 `inspect / query / apply(dryRun) / diff / verify / toTools` 闭环，无需再安装重型 AI 框架，单装任意一个包即可直接接入 OpenAI / Gemini / Anthropic / MCP。
4. **渲染层禁止 Canvas 2D，统一采用 WebGPU / WebGL2 + 虚拟列表**：
   - 高频格栅与海量图元（Sheet 格网与图表、Slides、Whiteboard）使用 **WebGPU 主路径 + WebGL2 自动回退** 的 GPU Instanced / SDF 渲染；
   - 文本密集与流式结构（Doc、Base、Sheet 单元格文本）采用 **Fenwick Tree 动态虚拟列表 / 池化 2D 虚拟 DOM 窗格**，保住浏览器原生文字排版、CJK/Emoji、IME 与无障碍能力，彻底避免重写整套 Canvas 2D 排版引擎。
5. **与 `apps/web` 单一事实来源（Single Source of Truth）**：把当前散落在 `apps/web/src/pages/sheet/`、`apps/web/src/pages/base/`、`apps/web/src/editor/` 的纯模型与引擎下沉回 `packages/*`，Web 应用反向消费 SDK，消除维护两套实现的割裂。

---

## 2. 包拓扑与独立安装依赖矩阵

### 2.1 分层架构图

```mermaid
flowchart TD
  subgraph L0["L0 极简底层共享包 (Zero 3rd-party Deps)"]
    OOXML["@zseven-w/ooxml (ZIP DEFLATE/STORE + Safe XML)"]
    COLLAB["@zseven-w/collab (CRDT + SyncClient + Adapters)"]
  end

  subgraph L1["L1 独立 Headless + AI-Native SDK (单包独立安装, 互相零依赖)"]
    SHEET["@zseven-w/sheet-sdk"]
    DOC["@zseven-w/doc-sdk"]
    SLIDES["@zseven-w/slides-sdk"]
    BOARD["@zseven-w/whiteboard-sdk"]
    BASE["@zseven-w/base-sdk (NEW)"]
  end

  subgraph L2["L2 独立轻量 UI 包 (WebGPU/WebGL2 + 虚拟列表, 零 Canvas 2D)"]
    GPU["@zseven-w/render-gpu (WebGPU/WebGL2 + Fenwick Virtualizer)"]
    SHEET_UI["@zseven-w/sheet-ui"]
    DOC_UI["@zseven-w/doc-ui"]
    SLIDES_UI["@zseven-w/slides-ui"]
    BOARD_UI["@zseven-w/whiteboard-ui"]
    BASE_UI["@zseven-w/base-ui"]
  end

  subgraph L3["L3 可选 AI 入口 (原生 Go 单二进制)"]
    MCP["jiange-cli / jiange-mcp (Go 单二进制: MCP Server + CLI)"]
  end

  SHEET --> OOXML
  DOC --> OOXML
  DOC -. "可选 peer/subpath (CRDT模式)" .-> COLLAB
  SLIDES --> OOXML
  BOARD --> OOXML

  SHEET_UI --> SHEET
  SHEET_UI --> GPU
  DOC_UI --> DOC
  DOC_UI --> GPU
  SLIDES_UI --> SLIDES
  SLIDES_UI --> GPU
  BOARD_UI --> BOARD
  BOARD_UI --> GPU
  BASE_UI --> BASE
  BASE_UI --> GPU

  MCP -. "按需组合已安装 SDK" .-> SHEET
  MCP -.-> DOC
  MCP -.-> SLIDES
  MCP -.-> BOARD
  MCP -.-> BASE
```

### 2.2 包清单、依赖边界与体积预算

| 包名 | 层级 | 运行时依赖 | 目标体量（min+gzip） | 相对现状的关键变化 |
| --- | --- | --- | --- | --- |
| `@zseven-w/ooxml` | L0 | **0** | `< 8 KB` | 新增原生 `CompressionStream("deflate-raw")` 压缩写入 + 可配置配额 |
| `@zseven-w/collab` | L0 | **0** | `< 20 KB` | 表格 CRDT 转正；新增 `./ws`、`./storage` 可选轻量子路径 |
| `@zseven-w/sheet-sdk` | L1 | `@zseven-w/ooxml` | `< 45 KB` | 下沉 `apps/web` 工作簿/规则/图表/透视表/协同合并；重写增量公式引擎（120+ 函数）；新增 AI Facade & Tools |
| `@zseven-w/doc-sdk` | L1 | `@zseven-w/ooxml`（`collab` 可选或子路径） | `< 35 KB` | **断开对 `@zseven-w/whiteboard-sdk` 的强依赖**（移除 [markdown.ts](../packages/doc-sdk/src/markdown.ts#L1) 硬导入，改为可选 `renderFlowchart` 钩子 + 25 行内置极简降级）；新增纯单机 `Document` Facade 与 AI Tools |
| `@zseven-w/slides-sdk` | L1 | `@zseven-w/ooxml` | `< 28 KB` | 扩展母版/主题/富文本/表格/媒体模型；升级 PPTX 读写；新增纯 TS SVG 渲染与版面诊断 |
| `@zseven-w/whiteboard-sdk` | L1 | `@zseven-w/ooxml` | `< 25 KB` | 新增 Mermaid 双向解析、DAG 自动布局、纯 TS SVG 渲染、拓扑诊断与 AI Tools |
| `@zseven-w/base-sdk` | L1 | **0** | `< 25 KB` | **新增**：下沉 `apps/web/src/pages/base/` 多表/字段/视图/公式/仪表盘/CSV/Undo |
| `@zseven-w/render-gpu` | L2 共享 | **0** | `< 22 KB` | **新增**：WebGPU + WebGL2 双后端 Instanced/SDF 管线 + Fenwick Tree 1D/2D 虚拟视口引擎 |
| `@zseven-w/*-ui`（5 个） | L2 | 对应 `*-sdk` + `@zseven-w/render-gpu`（框架无关核心，React 仅作 `./react` 可选 peer） | 各 `18–35 KB` | **新增**：每个品类可单独安装嵌入，提供原生 Web Component / `mount(el)` + 极薄 React Wrapper |
| `jiange-cli` / `jiange-mcp`（Go） | L3 | **0 运行时依赖（Go 静态单二进制）** | 单文件可执行程序 | **新增**：原生 Go 实现的 MCP Server（stdio / Streamable HTTP）与 `jiange` CLI，毫秒级冷启动，无需 Node.js 环境，复用 `server/collab` 等 Go 内核并与 TS SDK 保持同一份 JSON Schema 工具协议 |

> [!IMPORTANT]
> **解除 `@zseven-w/doc-sdk` 的跨包耦合是第一步**：目前 [packages/doc-sdk/src/markdown.ts](../packages/doc-sdk/src/markdown.ts#L452-L458) 仅有一行 `toMermaid(readFlow(b.props))` 调用了 `@zseven-w/whiteboard-sdk`。将其改为 `ExportMarkdownOptions.renderFlowchart?: (props: Record<string, string>) => string` 并附带极简内置节点/边文本提取后，`doc-sdk` 立刻与 `whiteboard-sdk` 彻底解耦。

---

## 3. 统一 AI-Native 交互规范

为了保持单包独立安装，**不强制各包引入一个庞大的 `@jiange/ai-core` 运行时依赖**，而是约定一套结构化一致的 TypeScript 接口契约（Structural Contract）。每个 L1 SDK 的核心 Facade 对象（`Workbook`、`Document`、`Presentation`、`Board`、`Base`）全部实现同一套 AI-Native 原语：

### 3.1 核心契约定义

```ts
export type InspectDetail = "outline" | "summary" | "full";

export interface InspectOptions {
  /** 控制输出粒度：outline 最省 Token，summary 含样例数据，full 含完整内容 */
  detail?: InspectDetail;
  /** 软性 Token 预算上限（按字符/4 估算），超限时确定性截断并返回续读游标 */
  maxTokens?: number;
  /** 局部聚焦（如 Sheet 名/A1 区域、Doc 章节 ID、Slide 索引） */
  focus?: string;
}

export interface InspectResult<TSummary = unknown> {
  kind: "sheet" | "doc" | "slides" | "whiteboard" | "base";
  version: number;
  /** 可直接放入 LLM Prompt 的紧凑文本/Markdown 视图 */
  promptText: string;
  /** 机器可读的结构化摘要 */
  summary: TSummary;
  estimatedTokens: number;
  truncated: boolean;
  nextCursor?: string;
}

export interface ApplyOptions {
  /** 预演模式：完整校验与重算并返回 diff 和 diagnostics，但不修改原状态 */
  dryRun?: boolean;
  /** 原子事务：任一操作失败则整批回滚（默认 true） */
  atomic?: boolean;
  /** 用于历史记录与审计的来源标记 */
  actor?: { kind: "ai" | "user" | "system"; id?: string; reason?: string };
}

export interface Diagnostic {
  severity: "error" | "warning" | "info";
  code: string;
  target: string;          // 如 "Sheet1!C12"、"block:1:8"、"slide:3/shape:s2"
  message: string;
  suggestion?: string;     // 给 AI 自动修复的结构化提示
}

export interface ApplyResult<TDiff = unknown> {
  ok: boolean;
  dryRun: boolean;
  appliedCount: number;
  diff: TDiff;
  diagnostics: Diagnostic[];
  undoToken?: string;
  error?: { index: number; code: string; message: string };
}

export interface ToolDefinition {
  name: string;
  description: string;
  /** 标准 JSON Schema (Draft 2020-12)，直接兼容 OpenAI / Gemini / Anthropic / MCP */
  inputSchema: Record<string, unknown>;
}

export interface AgentToolkit {
  readonly tools: readonly ToolDefinition[];
  execute(name: string, args: Record<string, unknown>): Promise<unknown> | unknown;
}
```

### 3.2 AI Agent 确定性闭环

```mermaid
sequenceDiagram
  participant Agent as "AI Agent / LLM"
  participant Tools as "SDK AgentToolkit (toTools)"
  participant Engine as "Headless SDK Facade"

  Agent->>Tools: "1. inspect(detail='outline', maxTokens=1500)"
  Tools->>Engine: "读取紧凑结构与表头/大纲"
  Engine-->>Agent: "低 Token 语义摘要 + 稳定定位 ID"

  Agent->>Tools: "2. query(target) 按需局部读取"
  Engine-->>Agent: "精确切片数据"

  Agent->>Tools: "3. apply(ops, dryRun=true) 事务预演"
  Engine-->>Agent: "结构化 Diff + 公式重算/版面诊断预览"

  Agent->>Tools: "4. apply(ops) 原子提交"
  Engine-->>Agent: "ok=true + undoToken + diff"

  Agent->>Tools: "5. verify() 确定性自检"
  Engine-->>Agent: "0 errors (或具体 #REF!/溢出/重叠定位与修复建议)"

  Agent->>Tools: "6. export (XLSX / DOCX / PPTX / XMind / SVG)"
  Engine-->>Agent: "标准字节流 + 保真告警列表"
```

> [!TIP]
> **为什么这比 Univer 的 AI Harness 更轻更快？**  
> 整个 `inspect → dryRun → apply → verify → export` 闭环在纯 Node.js / Edge Worker 内存中以**毫秒级**完成，不需要启动浏览器、不依赖重型 DI 容器、不依赖服务端 Exchange 转换服务；同时 `slides-sdk` 和 `whiteboard-sdk` 的纯 TS SVG 输出让多模态模型可以直接审图，无需起 Puppeteer/Playwright。

---

## 4. 高性能渲染架构：WebGPU / WebGL2 + 虚拟列表（零 Canvas 2D）

### 4.1 核心原则：拒绝 Canvas 2D 黑盒，各取所长

本架构**完全不使用 HTML5 Canvas 2D（`getContext("2d")`）做视口渲染**，由共享轻内核 `@zseven-w/render-gpu` 提供两大核心原语：

1. **`GpuSurface`（WebGPU 主路径 + WebGL2 自动降级）**：
   - 运行时优先探测 `navigator.gpu`（WebGPU），不可用时无缝回退到 `WebGL2RenderingContext`；两者共用完全相同的 **Packed `Float32Array` Instance Buffer 布局**，业务 UI 包零感知差异。
   - 仅包含 4 条极简通用管线（WGSL + 对等 GLSL 300 es，总代码量控制在 ~1,500 行内）：
     - `RectInstancedPipeline`：单次 Instanced Draw Call 批量绘制数千个单元格背景、条件格式色块、合并遮罩、选区框、边框、数据条、圆角矩形（片元着色器内置 SDF 抗锯齿圆角与描边，任意缩放零锯齿）。
     - `LineCurvePipeline`：批量绘制网格线、冻结分割线、流程图折线/贝塞尔连线、折线图/面积图、压感笔迹三角带（Ribbon Mesh）。
     - `ArcPiePipeline`：SDF 椭圆、扇形/饼图、环形图、箭头端点。
     - `GlyphAtlasPipeline`（可选高密度通道）：当需要纯 GPU 渲染超密集文字（如表格缩放 `< 60%` 同屏数千格、或白板缩放全景）时，采用 Shelf-Packed 动态纹理图集批量绘制字形。
2. **`FenwickVirtualizer`（1D / 2D 动态尺寸虚拟视口引擎）**：
   - 使用 **Fenwick Tree（树状数组）** 维护可变行高/列宽/块高前缀和：
     - `offsetToIndex(px)`：`O(log N)` 二分提升定位；
     - `indexToOffset(i)`：`O(log N)`；
     - `setSize(i, nextSize)`：`O(log N)` 增量更新。
   - 即使表格达到 `1,048,576 × 16,384` 或文档达到 `50,000` 块，滚动定位耗时恒定在 `< 0.05 ms`，内存仅按**非默认尺寸的稀疏覆盖表 + 分块树状数组**分配。

### 4.2 各品类 UI 渲染分层方案

```mermaid
flowchart LR
  subgraph SHEET_LAYER["@zseven-w/sheet-ui 混合架构 (1M×16K 稳态 60/120fps)"]
    direction TB
    S1["底层: WebGPU / WebGL2 Instanced Surface<br/>网格线 · 单元格底色/边框 · 合并/冻结阴影 · 选区/公式高亮 · 协作者光标 · 嵌入式图表"]
    S2["中层: 2D Pooled Virtual DOM Text Layer<br/>严格限定视口+overscan (最多 ~450 复用节点), translate3d 零挂载滚动, 原生 CJK/Emoji/ARIA"]
    S3["顶层: 单例 Active Editor + Floating Overlay<br/>仅当前编辑格挂载 1 个 input/IME + 下拉验证/筛选浮层"]
    S1 --> S2 --> S3
  end
```

| UI 包 | 渲染组合 | 关键性能优化手段 | 解决的现状痛点 |
| --- | --- | --- | --- |
| **`@zseven-w/sheet-ui`** | **WebGPU/WebGL2 Instanced 背景/边框/选区/图表层** + **池化 2D 虚拟 DOM 文本层**（极度缩小时可切 GPU Glyph Atlas） | ① 滚动帧零 React Reconcile：直接通过 `RAF` 驱动虚拟节点池复用（`node.style.transform` + `textContent`）与 GPU `writeBuffer`；<br>② 预分配双缓冲 `Float32Array`，滚动期间零堆内存分配（Zero-GC）；<br>③ 冻结窗格拆分为 4 个 GPU Scissor Viewport（左上/右上/左下/右下）一次渲染完成 | 彻底替换当前 [sheet-page.tsx](../apps/web/src/pages/sheet/sheet-page.tsx#L1997-L2033) 的全量 React DOM `div` 渲染（千格即卡顿） |
| **`@zseven-w/doc-ui`** | **1D 动态高度虚拟列表（Fenwick + ResizeObserver）** + 原生 DOM 富文本编辑 | 仅挂载视口内 20–50 个可见块，离屏块保持高度占位缓存；块内表格/嵌板复用各自轻量组件；大文档打开首屏 `< 30ms` | 解决万字/千块长文档 DOM 节点爆炸与输入延迟 |
| **`@zseven-w/slides-ui`** | **WebGPU/WebGL2 SDF 场景图** + 单例文字编辑浮层 | 所有图形、线条、阴影、对齐参考线、缩略图由 GPU 渲染；支持平滑 120fps 缩放与拖拽；文字编辑时按世界矩阵精准叠放单例 DOM 编辑框 | 告别 SVG/DOM 多图形重排抖动 |
| **`@zseven-w/whiteboard-ui`** | **WebGPU/WebGL2 无限画布** + R-Tree 视锥裁剪 + 单例文字浮层 | 平移缩放只更新 `mat3` Camera Uniform（0 重新布局）；笔迹采用 GPU 三角带批渲染；10,000+ 节点/笔迹稳态 120fps | 解决当前 [flowchart-block.tsx](../apps/web/src/editor/flowchart/flowchart-block.tsx#L186) 全量 SVG DOM 节点上限问题 |
| **`@zseven-w/base-ui`** | **2D 虚拟列表（Grid/Kanban/Gallery）** + **WebGPU/WebGL2 甘特时间轴与仪表盘图表** | 10 万条记录按视图索引切片虚拟滚动；甘特条带与大量图表由 GPU Instanced 批绘制 | 支撑十万行级多维表格流畅筛选滚动 |

### 4.3 框架无关挂载规范（极轻集成）

所有 `@zseven-w/*-ui` 包核心均使用纯 TypeScript + DOM + WebGPU/WebGL2，**不强绑 React/Vue**：

```ts
// 1) 原生挂载（任何框架通用）
import { Workbook } from "@zseven-w/sheet-sdk";
import { mountSheetView } from "@zseven-w/sheet-ui";

const wb = await Workbook.fromXlsx(bytes);
const view = mountSheetView(document.getElementById("app")!, wb, {
  renderer: "auto",        // "webgpu" | "webgl2" | "auto"
  virtualOverscan: 2,
  readOnly: false,
});
view.dispose();

// 2) React 可选极薄封装（@zseven-w/sheet-ui/react）
import { SheetView } from "@zseven-w/sheet-ui/react";
```

---

## 5. 数据结构、计算引擎与 OOXML 性能规范

“性能要好”不仅靠渲染层，底层数据、公式计算与序列化同样必须消除瓶颈：

### 5.1 Sheet 稀疏存储与样式驻留（Style Interning）

- **稀疏网格索引**：单元格按 `Map<number, SparseRow>`（或 Morton/Packed BigInt 坐标 `(row << 15) | col`）存储，空单元格零内存；
- **样式池去重**：工作簿维护全局 `StyleTable`（canonical hash → `styleId: number`），每个单元格仅存 1 个整数 `styleId`，10 万格相同样式表头内存开销降低 95%+；
- **稳定轴 ID 与位置映射**：保留与现有服务端兼容的 `SheetAxis`（`id`, `pos`, `size`），同时建立 `O(1)` 双向查找表（`rowId ↔ rowIndex`），避免像现有 [buildWorksheetGridMap](../apps/web/src/pages/sheet/workbook-engine.ts#L59-L72) 那样在每次计算/排序/筛选时重复全量重建 `Map`。

### 5.2 增量公式引擎 + Web Worker（`@zseven-w/sheet-sdk/formula` & `/worker`）

彻底重构当前全表重算模式，采用 **四段式增量流水线**：

1. **AST 缓存**：公式词法与语法解析生成紧凑 AST，按规范化公式串（或 R1C1 模式）缓存复用；
2. **双向依赖图（DAG）**：
   - `precedents: Map<CellAddr, Set<CellOrRangeRef>>`
   - `dependents: Map<CellAddr, Set<CellAddr>>` + 按列/行区间索引的 `RangeWatcher`（避免大区域引用如 `SUM(A1:A100000)` 展开 10 万条边！）；
3. **脏子图拓扑增量重算**：
   - 当某批次单元格变更时，仅沿 `dependents` + `RangeWatcher` 标记受影响节点，对脏子图做 Kahn 拓扑排序并检测环（`#CYCLE!`），未受影响公式零重算；
4. **Web Worker 异步分片（可选子路径 `@zseven-w/sheet-sdk/worker`）**：
   - 主线程通过二进制增量指令与 Worker 通信，Worker 按 `chunkSize = 500` 批量计算并回传 `EvalPatch`（Transferable `ArrayBuffer`），保证大表重算期间 UI 帧率无抖动。

### 5.3 `@zseven-w/ooxml` 压缩与安全性能升级

- **DEFLATE 写入**：[packages/ooxml/src/zip.ts](../packages/ooxml/src/zip.ts) 新增 `createZipAsync(entries, { compression: "deflate" | "store" })`，使用平台原生 `CompressionStream("deflate-raw")`（Browser / Node 18+ 内置，零外部依赖），同时保留同步 `createZip`（STORE）兼容；
- **XLSX 共享字符串表（`xl/sharedStrings.xml`）**：导出时对重复字符串自动写入 `sst` 去重，结合 DEFLATE 压缩，5 万格报表文件体积减少 70%–85%；
- **可配置配额**：默认保持严格防弹上限（防 Zip Bomb / XML 炸弹 / DTD 注入），同时开放 `limits` 配置项允许受控服务端/本地工具提升上限（如 500,000 单元格、100 MiB）。

---

## 6. 分包 API 规范与功能补齐清单

### 6.1 `@zseven-w/sheet-sdk`（首期核心标杆）

**现有问题**：SDK 仅含 5 个公式和 100×26 预览格，正式工作簿/29 函数/规则/图表/透视表/协同合并全部滞留在 `apps/web/src/pages/sheet/`。

**补齐目标**：
1. **下沉应用层全部纯逻辑**：把 `workbook-engine`、`sheet-rules`、`sheet-analytics`、`sheet-collab`、`workbook-xlsx` 全部迁入 `@zseven-w/sheet-sdk`，剥离 `@/lib/api` 依赖，并让 `apps/web` 直接改为导入 `@zseven-w/sheet-sdk`。
2. **高层 `Workbook` Facade API**：
   ```ts
   import { Workbook, createSheetTools } from "@zseven-w/sheet-sdk";

   const wb = await Workbook.fromXlsx(bytes);
   wb.sheet("Sales").setCell("C2", "=XLOOKUP(A2, PriceList!A:A, PriceList!B:B, 0)");
   wb.recalculate(); // 仅增量重算脏子图

   // AI-Native 原语
   const view = wb.inspect({ detail: "summary", maxTokens: 2000 });
   const dry = wb.apply([{ op: "setCells", sheet: "Sales", cells: [{ a1: "D2", raw: "=B2*C2" }] }], { dryRun: true });
   const issues = wb.verify(); // 公式错误 / 数据验证违规 / 图表引用失效
   const toolkit = createSheetTools(wb); // 直接喂给 LLM / MCP
   ```
3. **公式引擎补齐至 120+ 高频 Excel 函数**（覆盖企业报表与 AI 分析 95%+ 场景）+ **自定义函数注册**（`wb.registerFunction(name, fn)`）+ **命名区域（Defined Names）** + **整列/整行引用（`A:A`、`1:1`）** + **基础动态数组溢出（`#SPILL!`）**：
   - **查找与引用**：`VLOOKUP`, `HLOOKUP`, `XLOOKUP`, `INDEX`, `MATCH`, `XMATCH`, `CHOOSE`, `ROW`, `COLUMN`, `ROWS`, `COLUMNS`, `OFFSET`, `INDIRECT`, `TRANSPOSE`, `HYPERLINK`
   - **条件聚合与统计**：`SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `COUNTA`, `COUNTBLANK`, `COUNTIF`, `COUNTIFS`, `SUMIF`, `SUMIFS`, `AVERAGEIF`, `AVERAGEIFS`, `MAXIFS`, `MINIFS`, `SUMPRODUCT`, `MEDIAN`, `MODE`, `STDEV`, `STDEV.S`, `STDEV.P`, `VAR.S`, `VAR.P`, `PERCENTILE`, `QUARTILE`, `RANK`, `LARGE`, `SMALL`
   - **逻辑与判断**：`IF`, `IFS`, `SWITCH`, `IFERROR`, `IFNA`, `AND`, `OR`, `NOT`, `XOR`, `TRUE`, `FALSE`, `ISBLANK`, `ISERROR`, `ISERR`, `ISNA`, `ISNUMBER`, `ISTEXT`, `ISLOGICAL`, `ISFORMULA`
   - **文本处理**：`CONCAT`, `CONCATENATE`, `TEXTJOIN`, `LEFT`, `RIGHT`, `MID`, `LEN`, `FIND`, `SEARCH`, `SUBSTITUTE`, `REPLACE`, `TRIM`, `CLEAN`, `UPPER`, `LOWER`, `PROPER`, `TEXT`, `VALUE`, `REPT`, `EXACT`, `CHAR`, `CODE`, `SPLIT`
   - **日期与时间**：`TODAY`, `NOW`, `DATE`, `TIME`, `YEAR`, `MONTH`, `DAY`, `HOUR`, `MINUTE`, `SECOND`, `DATEVALUE`, `DATEDIF`, `DAYS`, `EDATE`, `EOMONTH`, `WEEKDAY`, `WEEKNUM`, `ISOWEEKNUM`, `WORKDAY`, `NETWORKDAYS`, `YEARFRAC`
   - **数学与财务**：`ABS`, `INT`, `TRUNC`, `ROUND`, `ROUNDUP`, `ROUNDDOWN`, `MROUND`, `CEILING`, `FLOOR`, `MOD`, `POWER`, `SQRT`, `SIGN`, `RAND`, `RANDBETWEEN`, `PI`, `EXP`, `LN`, `LOG`, `LOG10`, `SIN`, `COS`, `TAN`, `PRODUCT`, `SUBTOTAL`, `PMT`, `PV`, `FV`, `NPV`, `IRR`, `RATE`, `NPER`
   - **动态数组**：`FILTER`, `SORT`, `SORTBY`, `UNIQUE`, `SEQUENCE`
4. **XLSX & CSV 完整保真升级**：
   - 新增 **行高（`<row ht>`）与列宽（`<cols><col width>`）** 读写；
   - 新增 **共享公式（`<f t="shared">`）读取展开** 与 **ISO 日期（`t="d"`）** 解析；
   - 新增 **数据验证（`<dataValidations>`）、条件格式（`<conditionalFormatting>`）、命名区域（`<definedNames>`）、超链接（`<hyperlinks>`）、批注（`comments.xml`）** 读写；
   - 新增 RFC 4180 **CSV 读写**（与现有 TSV 并列）；
   - 升级数字格式化引擎（支持完整 Excel 格式串解析，而不仅限 7 个枚举值）。

### 6.2 `@zseven-w/doc-sdk`

**补齐目标**：
1. **彻底解耦 `@zseven-w/whiteboard-sdk`**，并支持无协同场景下极简初始化（无需手动构造 `clientId` / `ROOT` / `Tx`）。
2. **高层 `Document` Facade**：
   - `Document.create()` / `Document.fromMarkdown(md)` / `Document.fromDocx(bytes)` / `Document.fromHtml(html)` / `Document.fromCollabDoc(doc)`；
   - **章节与块寻址**：`outline()`、`readSection(headingOrId)`、`findBlocks(query)`；
   - **安全查找替换**：保留字符级 `marks` 且跳过公式/受保护卡片的原子替换（下沉 `apps/web/src/editor/atomic-find-*` 纯算法）；
   - **修订建议（Suggestion）与评论锚点模型**：下沉建议插入/删除/接受/拒绝与跨段评论定位模型；
   - **HTML 双向转换**：补齐 Markdown + DOCX + HTML + PlainText 四格式互通；
   - **DOCX 保真增强**：完善脚注/尾注、嵌套列表、页边距与单元格多段样式，保留完整 `docxExportLosses` 诊断。
3. **AI Tools (`createDocTools`)**：`doc_inspect`、`doc_read_section`、`doc_search`、`doc_patch_blocks`、`doc_edit_table`、`doc_suggest_edit`、`doc_verify`。

### 6.3 `@zseven-w/slides-sdk`

**补齐目标**：
1. **升级核心数据模型**（从当前 17 行 [model.ts](../packages/slides-sdk/src/model.ts) 升级为完整 `Deck` 模型）：
   - 全局 `Theme`（主辅色板、标题/正文字体）与 `Master / Layout` 继承；
   - 形状内多段富文本（段落对齐、项目符号/编号列表、行距、run 级样式）；
   - 新增 `table`、`chart`、`image`（含字节/引用）元素类型；
   - 页面切换（`transition`）与基础进入动画元数据；
   - 内置轻量 `HistoryStack`（撤销/重做）。
2. **PPTX 读写增强**：支持嵌入图片（`ppt/media/*`）导出与导入、原生表格（`a:tbl`）、多段富文本与主题色映射。
3. **纯 TS 确定性 SVG 渲染器（`renderSlideToSvg(slide, deck)`）**：零 DOM 生成精准 16:9 SVG，可直接转 PNG 或交由多模态 AI 做视觉质量检查。
4. **AI 版面诊断（`verify()`）**：自动检测**文本溢出估算**（基于字号/宽高的字符行宽测算）、**元素重叠冲突**、**超出画布越界**、**文字与背景 WCAG 对比度不足**，给出具体修复坐标建议！

### 6.4 `@zseven-w/whiteboard-sdk`

**补齐目标**：
1. **高层 `Board` Facade**：统一封装流程图、思维导图、手绘笔迹、评论锚点与历史栈。
2. **Mermaid 双向支持**：补齐 `fromMermaid(code)`（解析 `flowchart` / `graph` / `mindmap` 为 `FlowGraph`，与现有 `toMermaid` 形成闭环）。
3. **流程图自动分层布局（Sugiyama / Layered DAG Auto-Layout）**：AI 生成节点与连线后，无需手算坐标即可一键自动排布防重叠。
4. **纯 TS SVG 导出器（`renderBoardToSvg(graph)`）** + **拓扑诊断 `verify()`**（悬空边、孤立节点、节点碰撞重叠、环检测）。

### 6.5 `@zseven-w/base-sdk`（新增独立包）

从 `apps/web/src/pages/base/` 下沉并剥离网络耦合，零外部依赖：
1. **多表 Schema & Record 引擎**：13+ 字段类型校验、默认值填充、关联（`link`）与查找（`lookup`）求值、批量原子变更、Undo 栈；
2. **视图查询引擎**：筛选（`and/or` 组合条件）、多列排序、分组聚合、隐藏字段、条件行填色；
3. **Base 公式引擎**：下沉 [apps/web/src/pages/base/formula.ts](../apps/web/src/pages/base/formula.ts) 并补齐函数与拓扑依赖图；
4. **仪表盘聚合引擎**：下沉 [apps/web/src/pages/base/dashboard-model.ts](../apps/web/src/pages/base/dashboard-model.ts)（KPI / 柱 / 条 / 饼 / 折线 / 透视聚合）；
5. **CSV / TSV 导入导出** + **AI Tools (`createBaseTools`)**：`base_inspect`、`base_query`、`base_mutate_records`、`base_update_schema`、`base_verify`。

### 6.6 `@zseven-w/collab` 与 `@jiange/mcp`

- **`@zseven-w/collab`**：
  - 推进 [table-experimental.ts](../packages/collab/src/table-experimental.ts) 完成 ID 分配器、Wire Codec 集成和 `SyncClient` 接入，解除 `table_unsupported` 阻断；
  - 新增可选轻量子路径：`@zseven-w/collab/ws`（标准 WebSocket 重连/心跳/退避适配器）与 `@zseven-w/collab/storage`（离线草稿持久化接口 + IndexedDB/Memory 参考实现）；
  - 支持 AI Agent 作为带独立 `clientId` 与身份标识的协作者接入实时房间。
- **Go MCP Server & CLI（`server/cmd/jiange-cli` / `jiange-mcp`）**：
  - 使用 **Go 语言**实现，编译为跨平台零依赖单二进制可执行文件（毫秒级冷启动，无需安装 Node.js）；
  - 与 TS SDK 共享同一套声明式 Tool JSON Schema 协议与操作/诊断契约，同时提供：
    - MCP Server（`jiange mcp`：支持 `stdio` 与 Streamable HTTP，直连 Claude / Cursor / Codex / Antigravity）；
    - CLI 工具（`jiange <sheet|doc|slides|board|base> <inspect|query|patch|verify|convert>`），既可直接处理本地 Office 文件，也可对接 Jiange Go 后端协同房间。

---

## 7. 量化性能 SLA 与 Benchmark 门禁

仓库新增 `benchmarks/` 自动化性能基准，作为与单测、覆盖率同级的 CI 门禁：

| 类别 | 基准场景 | 目标 SLA |
| --- | --- | --- |
| **包体积（独立安装）** | 任意单个 Headless SDK（含 `@zseven-w/ooxml`） | `<= 55 KB` min+gzip（远轻于 Univer 核心套件） |
| **Sheet 滚动性能** | `100,000 × 50` 工作表快速滚动（WebGPU / WebGL2 + 池化 2D 虚拟窗格） | `>= 60 fps`（120Hz 屏目标 `>= 100 fps`），单帧 JS 耗时 `< 4 ms`，滚动中堆内存增量 `≈ 0` |
| **Sheet 增量公式** | 10,000 条公式工作表修改 1 个上游单元格（影响 200 格） | 增量重算 `< 5 ms`（全表冷启动重算 `< 120 ms`，Worker 不阻塞主线程） |
| **XLSX 编解码** | 50,000 单元格多表工作簿读取 / DEFLATE 压缩导出 | 读取 `< 400 ms`，写出 `< 500 ms`，峰值内存 `< 150 MB` |
| **Doc 虚拟列表** | 5,000 块（约 20 万字）长文档加载与连续滚动 | 首屏渲染 `< 40 ms`，滚动 `>= 60 fps`，DOM 节点数恒定 `< 120` 块 |
| **Whiteboard GPU 画布** | 5,000 节点 + 5,000 连线/笔迹缩放平移（WebGPU / WebGL2） | `>= 60 fps`（视锥剔除 `< 2 ms`） |
| **AI 交互开销** | 10,000 行工作簿执行 `inspect({ detail: "summary", maxTokens: 1500 })` | 耗时 `< 15 ms`，输出严格 `<= 1,500 tokens` |

---

## 8. 兼容迁移与工程化治理

1. **`apps/web` 无缝迁移**：每完成一个 SDK 下沉，`apps/web` 中对应模块改为薄 re-export 或直接消费 SDK，保持现有 Go + Vitest + E2E 脚本全量通过。
2. **清理导出路径噪音**：在 `0.2.0` 正式标记 `xlsxRead`、`columnWidths`、`columnMove`、`blockStyles`、`tableCells`、`inkGeometry` 等历史 camelCase 子路径为 deprecated，在 `1.0.0` 移除。
3. **文档与校验同步**：立即同步修正 [headless-sdk.md](../headless-sdk.md)、[sheet-sdk/README.md](../packages/sheet-sdk/README.md) 与 [slides-sdk/README.md](../packages/slides-sdk/README.md)，并扩展 [verify-headless-sdks.mjs](../scripts/verify-headless-sdks.mjs) 验证**单包独立隔离安装**（即每个包仅安装自己声明的依赖，不允许隐式依赖其他兄弟包）。
4. **公开发布准备**：为每个包补齐 `exports`、strict `NodeNext` 类型校验、`sideEffects: false`（确保 Tree-Shaking）、独立 `CHANGELOG.md` 与 TypeDoc API 生成。

---

## 9. 分阶段实施路线图

| 阶段 | 核心交付物 | 验收里程碑 |
| --- | --- | --- |
| **Phase 1：基建解耦 + Sheet SDK 标杆** | ① `@zseven-w/ooxml` 支持 DEFLATE 压缩写入 + 可配置配额<br>② 解除 `doc-sdk -> whiteboard-sdk` 依赖<br>③ 下沉 `apps/web` 全部表格引擎到 `@zseven-w/sheet-sdk`<br>④ 新建 AST+DAG 增量公式引擎（120+ 函数 + 动态数组 + 自定义函数 + Worker）<br>⑤ XLSX 保真升级（行高列宽/共享公式/日期/验证/条件格式/批注/CSV）<br>⑥ `@zseven-w/sheet-sdk` 完整 `Workbook` Facade + AI-Native `inspect/apply/verify/toTools` | `sheet-sdk` 单包独立安装打包通过；`apps/web` 切换消费新版 `sheet-sdk` 全绿；公式与 XLSX 基准达标 |
| **Phase 2：补齐其余 4 个 Headless AI-Native SDK** | ① `@zseven-w/doc-sdk`：`Document` Facade、章节寻址、安全查找替换、Suggestion/Comment、HTML 互通、AI Tools<br>② `@zseven-w/slides-sdk`：完整 Deck/Theme/RichText/Table/Image 模型、PPTX 增强、纯 TS SVG 渲染、版面诊断与 AI Tools<br>③ `@zseven-w/whiteboard-sdk`：Mermaid 双向、DAG 自动布局、纯 TS SVG 导出、拓扑诊断与 AI Tools<br>④ 新增 `@zseven-w/base-sdk`：下沉 `apps/web/src/pages/base/` + AI Tools | 5 个业务 SDK 全部通过单包隔离安装、85%+ 覆盖率及 AI Tool 闭环测试 |
| **Phase 3：WebGPU/WebGL2 + 虚拟列表引擎与 `@zseven-w/sheet-ui`** | ① 新建 `@zseven-w/render-gpu`（WebGPU 主路径 + WebGL2 回退 + Fenwick 1D/2D 虚拟视口）<br>② 新建 `@zseven-w/sheet-ui`（GPU Instanced 格网/样式/选区/图表 + 池化 2D 虚拟 DOM 文本层 + React 薄封装）<br>③ `apps/web` 电子表格页接入 `@zseven-w/sheet-ui` 替换旧全量 DOM 渲染 | 10 万行表格 60/120fps 实测达标，WebGPU 与 WebGL2 双后端无头浏览器/真机验证通过 |
| **Phase 4：其余独立 UI 包 + 协同收口** | ① 落地 `@zseven-w/doc-ui`（动态虚拟列表）、`@zseven-w/slides-ui` / `@zseven-w/whiteboard-ui`（WebGPU/WebGL2 场景图）、`@zseven-w/base-ui`<br>② `@zseven-w/collab` 表格 CRDT 转正 + `./ws` & `./storage` 适配器 | 全部独立 UI 包可零框架/React 嵌入；多端协同与离线恢复门禁通过 |
| **Phase 5：Go MCP/CLI 与公开发布** | ① 原生 Go 单二进制 `jiange` CLI + MCP Server（复用共享 Tool JSON Schema 协议）<br>② 自动化性能 Benchmark 报告与文档站<br>③ 开放 npm 发布流水线与 Go Release 产物 | Claude / Cursor / Codex / Antigravity 通过 Go MCP 端到端读写校验 5 类 Office 文件 |

---

## 10. 评审确认项（Open Decisions）

在进入 Phase 1 编码前，请确认以下 4 个关键决策：

1. **许可协议（License）**：对外开源发布 `packages/*` 时，是否继续沿用当前 [LICENSE](../LICENSE) 中的自定义“SDK 免费 + 企业二开公开署名”条款，还是将 `packages/*` 独立切换为标准 OSI 协议（如 **Apache-2.0** 或 **MIT**）以降低企业采纳门槛？
2. **GPU 文本策略默认档位**：`@zseven-w/sheet-ui` 是否认同采用 **“WebGPU/WebGL2 渲染所有背景/网格/边框/选区/图表 + 池化 2D 虚拟 DOM 渲染可见文字（极度缩小时可切 GPU Glyph Atlas）”** 这一混合默认方案？（兼顾 120fps 性能与 CJK/IME/无障碍零缺陷）
3. **`@zseven-w/doc-sdk` 与 `@zseven-w/collab` 的关系**：希望 `doc-sdk` 默认依赖 `@zseven-w/collab`（保持单一 CRDT 底层，单机也可直接 `Document.create()` 无感使用），还是把 `@zseven-w/collab` 做成可选 peer，单机模式用极简 JSON 块树？
4. **首期代码启动范围**：评审通过后，是否立即按 **Phase 1** 开始落地（先解耦依赖 + `@zseven-w/ooxml` DEFLATE + 全面重构 `@zseven-w/sheet-sdk` 并同步迁移 `apps/web`）？
