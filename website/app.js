(() => {
  const SCREENS = {
    doc: {
      src: "assets/screens/doc.png",
      title: "OPENLARK · CLOUD DOCS",
      badge: "01 · GPU",
      alt: "OpenLark Cloud Docs with Embedded OpenPencil Block",
    },
    noema: {
      src: "assets/screens/noema_spaces.png",
      title: "NOEMA · MEMORY ENGINE",
      badge: "02 · NOEMA",
      alt: "Noema Memory Spaces and Security Gate",
    },
    kg: {
      src: "assets/screens/kg_board.png",
      title: "WHITEBOARD · KNOWLEDGE GRAPH",
      badge: "03 · GRAPH",
      alt: "Code Knowledge Graph Whiteboard",
    },
    op: {
      src: "assets/screens/op_prompt_dark.png",
      title: "OPENPENCIL · PRO STUDIO",
      badge: "04 · .OP",
      alt: "OpenPencil Studio AI Design Generation",
    },
    dsl: {
      src: "assets/screens/op_dsl_qa.png",
      title: "OPENPENCIL · .OP DSL AST",
      badge: "05 · DSL",
      alt: "OpenLark AI Q&A Decomposing .op DSL Modules and Layouts",
    },
  };

  const COMMANDS = {
    runtime: {
      cargo: "cargo run --release -p openlark-desktop -- --embedded-server --data-dir ./data",
      docker: "docker compose up -d --build",
      reverse: "openlark wiki reverse . --push",
    },
    sdk: {
      pnpm: "pnpm add @zseven-w/openlark-wasm @zseven-w/doc-sdk @zseven-w/openpencil-sdk @zseven-w/wiki-sdk",
      npm: "npm i @zseven-w/openlark-wasm @zseven-w/collab @zseven-w/whiteboard-sdk",
      ask: 'openlark design ask design/jiange.op "分析 jiange.op 设计稿有哪些模块和布局结构？"',
    },
  };

  const I18N = {
    zh: {
      "nav.showcase": "案例",
      "nav.workflow": "工作方式",
      "nav.opensource": "开源社区",
      "nav.openpencil": "OpenPencil",
      "nav.download": "下载体验",
      "hero.eyebrow": "开源 · 纯 RUST 全栈 · V0.4.0",
      "hero.title1": "一行代码，",
      "hero.title2": "长成记忆、图谱与设计。",
      "hero.subtitle":
        "从协同云文档、Noema 长期记忆到 OpenPencil 可编辑设计稿，同一套纯 Rust GPU 界面贯通桌面、移动与 Web，并提供 16 个 WASM TypeScript SDK。",
      "hero.ctaPrimary": "立即部署 v0.4.0",
      "hero.ctaSecondary": "Star on GitHub",
      "stage.doc": "云文档",
      "stage.noema": "Noema 记忆",
      "stage.kg": "知识图谱",
      "stage.op": "OpenPencil",
      "stage.dsl": ".op DSL 问答",
      "showcase.eyebrow": "OPENLARK · V0.4.0",
      "showcase.title": "OpenLark 协同工作台",
      "showcase.sub": "真实桌面 GPU 渲染画面。文档、长期记忆、代码图谱与矢量设计在同一工作区内互通生长。",
      "card1.title": "CLOUD DOCS",
      "card1.desc": "二进制 CRDT 实时协同文档，修订建议、Noema 沉淀与可交互 OpenPencil 设计块直接同页编辑。",
      "card2.title": "MEMORY & WIKI",
      "card2.desc": "Cortex 皮层记忆、Hippocampus 审核队列与敏感凭据拦截门禁，自动沉淀组织知识空间。",
      "card3.title": "CODE KNOWLEDGE",
      "card3.desc": "一键扫描本地代码库生成无限画布知识图谱白板，清晰映射模块依赖、符号关系与接口路径。",
      "card4.title": "OPENPENCIL AI",
      "card4.desc": "在亮/暗双色矢量画布内直接提问设计需求，离线本地秒出 21 图层可编辑组件与 Token 体系。",
      "feat1.title": "代码库直接倒推出记忆与主题图谱。",
      "feat1.desc": "基于 LLM-Wiki 设计范式，CLI 一键读取源码并生成结构化知识页面、Mermaid 架构图与零向量 PageIndex 主题目录。",
      "feat1.b1": "openlark wiki reverse . --push 自动识别 120+ 文件拓扑",
      "feat1.b2": "Noema DLP 安全门禁扫描拦截高危凭据，零密钥泄漏",
      "feat1.b3": "BM25 + PageIndex + 图谱三路 RRF 融合召回",
      "feat2.title": "不止会画图，还能通过 DSL 反向读懂设计稿。",
      "feat2.desc": "对任意设计好的 .op 文件直接向 OpenLark AI 提问，离线 AST 引擎立即拆解页面模块、布局方向、尺寸约束与可溯源路径。",
      "feat2.b1": "自动区分左右双栏工作台、分享抽屉、多维表格三段式等布局",
      "feat2.b2": "输出 horizontal / vertical、fill、gap 与子节点 DSL 树",
      "feat2.b3": "支持 openlark design ask 离线 CLI 与桌面端引用一键溯源",
      "feat3.title": "画布直出四端代码，WASM 驱动全套 TS SDK。",
      "feat3.desc": "OpenPencil 引擎与云文档、电子表格、白板、Wiki 一同编译至 Rust WASM，前端与 Node 零依赖同步调用并保持 100% v0.2.0 API 兼容。",
      "feat3.b1": "一键导出 HTML+Tailwind、React JSX、CSS 变量与鸿蒙 ArkTS",
      "feat3.b2": "16 个 @zseven-w/* v0.3.0 TypeScript 包开箱即用",
      "feat3.b3": "单二进制 CLI 与 39+ 纯 Rust MCP 工具直连编程智能体",
      "bento1.title": "二进制协同内核",
      "bento1.desc": "自研 Fugue/RGA 文本与 Peritext 富文本 CRDT，支持离线草稿、断线水位线重连补发与零冲突合并。",
      "bento2.title": "Noema 记忆与 RAG 问答",
      "bento2.desc": "内置 128 维语义检索、三路 RRF 召回与皮层/海马体记忆治理，文档与代码知识不随对话流失。",
      "bento3.title": "OpenPencil 双向引擎",
      "bento3.desc": "云文档内嵌画布与独立 Studio 实时同步；自带无障碍 Contrast/Token Lint 检查与 SVG 渲染。",
      "bento4.title": "表格 · 多维表 · 幻灯片",
      "bento4.desc": "160+ 函数增量 DAG 公式引擎、23 种多维字段与 7 种视图，完整支持 XLSX / DOCX / PPTX。",
      "bento5.title": "CLI + MCP 编程接口",
      "bento5.desc": "提供 39+ 纯 Rust MCP JSON-RPC 工具与离线 CLI，可接入 Claude Code、Codex 与任意 Agent 工作流。",
      "bento6.title": "16 个 WASM TS SDK",
      "bento6.desc": "涵盖 ooxml、collab、doc/sheet/slides/whiteboard/base/openpencil/wiki 与 WebGPU/WebGL2 渲染套件。",
      "comm.eyebrow": "OPENLARK · V0.4.0",
      "comm.title": "一行命令，开启纯 Rust 协同与记忆。",
      "comm.sub": "自托管 Axum + SQLite / PostgreSQL 服务端、原生全平台客户端与开源 WASM SDK，全部触手可及。",
      "stat.rust": "纯 Rust 引擎与 GPU UI",
      "stat.platforms": "全平台覆盖（桌面 / 移动 / 鸿蒙 / Web）",
      "stat.sdk": "WASM TypeScript SDK 包",
      "stat.version": "100% 兼容 v0.2.0 API",
      "comm.star": "Star on GitHub",
      "comm.npm": "npm @zseven-w SDKs",
      "cli.runLabel": "运行桌面客户端、服务端或代码倒推知识",
      "cli.sdkLabel": "安装 WASM TS SDK 或对 .op 设计稿运行 DSL 提问",
      "footer.sibling": "协同生态：OpenPencil (op.zseven.cn) ↗",
    },
    en: {
      "nav.showcase": "Showcase",
      "nav.workflow": "How it works",
      "nav.opensource": "Open source",
      "nav.openpencil": "OpenPencil",
      "nav.download": "Get Started",
      "hero.eyebrow": "OPEN SOURCE · PURE RUST · V0.4.0",
      "hero.title1": "From codebase to",
      "hero.title2": "docs, memory & UI.",
      "hero.subtitle":
        "Collaborative docs, Noema long-term memory, and editable OpenPencil designs — powered by one pure-Rust GPU toolkit across desktop, mobile, Web, and 16 WASM TypeScript SDKs.",
      "hero.ctaPrimary": "Deploy v0.4.0",
      "hero.ctaSecondary": "Star on GitHub",
      "stage.doc": "Cloud Docs",
      "stage.noema": "Noema Memory",
      "stage.kg": "Knowledge Graph",
      "stage.op": "OpenPencil",
      "stage.dsl": ".op DSL Q&A",
      "showcase.eyebrow": "OPENLARK · V0.4.0",
      "showcase.title": "Built in OpenLark",
      "showcase.sub": "Real GPU-rendered workspace screens. Docs, persistent memory, code graphs, and editable UI live together.",
      "card1.title": "CLOUD DOCS",
      "card1.desc": "Binary CRDT real-time documents with tracked suggestions, Noema capture, and live embedded OpenPencil blocks.",
      "card2.title": "MEMORY & WIKI",
      "card2.desc": "Cortex memory, Hippocampus review queue, and built-in secret scanning gates keep organizational knowledge clean.",
      "card3.title": "CODE KNOWLEDGE",
      "card3.desc": "Scan local repositories in one command into an infinite whiteboard graph mapping modules, symbols, and endpoints.",
      "card4.title": "OPENPENCIL AI",
      "card4.desc": "Prompt inside a light or dark vector studio to synthesize 21-layer editable components with design tokens offline.",
      "feat1.title": "Reverse-engineer repos into memory & topic catalogs.",
      "feat1.desc": "Inspired by LLM-Wiki, our CLI reads source code to build structured wiki docs, Mermaid maps, and zero-vector PageIndex catalogs.",
      "feat1.b1": "openlark wiki reverse . --push maps 120+ files automatically",
      "feat1.b2": "Noema secret gate blocks leaked credentials before persistence",
      "feat1.b3": "3-way RRF recall fusing BM25, PageIndex, and graph edges",
      "feat2.title": "Inspect designed .op files through structured DSL.",
      "feat2.desc": "Ask OpenLark AI about any .op file and the offline AST analyzer breaks down page modules, flex layouts, sizing, and clickable citations.",
      "feat2.b1": "Classifies dual-pane workspaces, drawers, and multi-tier grids",
      "feat2.b2": "Prints exact horizontal / vertical, fill, and gap DSL hierarchy",
      "feat2.b3": "Available via offline openlark design ask CLI and desktop UI",
      "feat3.title": "Export 4 code targets. Powered by Rust WASM SDKs.",
      "feat3.desc": "OpenPencil, Cloud Docs, Sheets, and Whiteboards compile directly to WASM, powering 16 TypeScript packages with full v0.2.0 API compatibility.",
      "feat3.b1": "One-click export to HTML+Tailwind, React JSX, CSS Vars, and ArkTS",
      "feat3.b2": "16 ready-to-use @zseven-w/* v0.3.0 npm packages",
      "feat3.b3": "Single-binary CLI and 39+ pure-Rust MCP tools for coding agents",
      "bento1.title": "Binary CRDT Kernel",
      "bento1.desc": "Custom Fugue/RGA text and Peritext rich-text CRDT with offline drafts, sequence-watermark catchup, and deterministic merge.",
      "bento2.title": "Noema Memory & Local RAG",
      "bento2.desc": "128-dim lexical/bigram retrieval, 3-way RRF fusion, and cortex/hippocampus memory curation across docs and code.",
      "bento3.title": "OpenPencil Two-Way Engine",
      "bento3.desc": "Live sync between embedded doc blocks and Pro Studio, plus automated contrast/token lint and SVG export.",
      "bento4.title": "Sheets · Bitable · Slides",
      "bento4.desc": "Incremental DAG formula engine (160+ functions), 23 Bitable field types, 7 views, and native XLSX / DOCX / PPTX.",
      "bento5.title": "CLI + MCP Agent Bridge",
      "bento5.desc": "Expose 39+ pure-Rust MCP JSON-RPC tools and offline CLI commands directly to Claude Code, Codex, and custom agents.",
      "bento6.title": "16 WASM TypeScript SDKs",
      "bento6.desc": "Headless packages for ooxml, collab, doc, sheet, slides, whiteboard, base, openpencil, wiki, and WebGPU UI.",
      "comm.eyebrow": "OPENLARK · V0.4.0",
      "comm.title": "Ship collaborative docs, memory & UI in pure Rust.",
      "comm.sub": "Self-host with Axum + SQLite or PostgreSQL, run native apps across 7 platforms, or embed the open-source WASM SDKs.",
      "stat.rust": "Pure-Rust Core & GPU UI",
      "stat.platforms": "Target Platforms (Desktop / Mobile / OHOS / Web)",
      "stat.sdk": "WASM TypeScript Packages",
      "stat.version": "100% v0.2.0 API Compatible",
      "comm.star": "Star on GitHub",
      "comm.npm": "npm @zseven-w SDKs",
      "cli.runLabel": "Launch desktop app, server, or LLM-Wiki reverse engineering",
      "cli.sdkLabel": "Install WASM TS SDKs or query .op files with DSL",
      "footer.sibling": "Sibling project: OpenPencil (op.zseven.cn) ↗",
    },
  };

  // Language switcher
  const langTrigger = document.getElementById("lang-trigger");
  const langMenu = document.getElementById("lang-menu");
  const langLabel = document.getElementById("lang-label");
  const langOptions = document.querySelectorAll(".lang-option");

  function setLanguage(lang) {
    const dict = I18N[lang] || I18N.zh;
    document.documentElement.lang = lang === "en" ? "en" : "zh-CN";
    if (langLabel) langLabel.textContent = lang === "en" ? "EN" : "简中";
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const key = el.getAttribute("data-i18n");
      if (dict[key]) el.textContent = dict[key];
    });
    langOptions.forEach((btn) => {
      const active = btn.getAttribute("data-lang") === lang;
      btn.classList.toggle("active", active);
      const check = btn.lastElementChild;
      if (check) check.textContent = active ? "✓" : "";
    });
  }

  if (langTrigger && langMenu) {
    langTrigger.addEventListener("click", (e) => {
      e.stopPropagation();
      const open = langMenu.classList.toggle("open");
      langTrigger.setAttribute("aria-expanded", String(open));
    });
    langOptions.forEach((btn) => {
      btn.addEventListener("click", () => {
        setLanguage(btn.getAttribute("data-lang") || "zh");
        langMenu.classList.remove("open");
        langTrigger.setAttribute("aria-expanded", "false");
      });
    });
    document.addEventListener("click", () => {
      langMenu.classList.remove("open");
      langTrigger.setAttribute("aria-expanded", "false");
    });
  }

  // Mobile menu toggle
  const mobileBtn = document.getElementById("mobile-menu-btn");
  const mobileDrawer = document.getElementById("mobile-drawer");
  if (mobileBtn && mobileDrawer) {
    mobileBtn.addEventListener("click", () => {
      const open = mobileDrawer.classList.toggle("open");
      mobileBtn.setAttribute("aria-expanded", String(open));
    });
    mobileDrawer.querySelectorAll("a").forEach((link) => {
      link.addEventListener("click", () => {
        mobileDrawer.classList.remove("open");
        mobileBtn.setAttribute("aria-expanded", "false");
      });
    });
  }

  // Hero stage preview switcher
  const stageImg = document.getElementById("hero-stage-img");
  const stageLabel = document.getElementById("hero-stage-label");
  const stageBadge = document.getElementById("hero-stage-badge");
  const stageTabs = document.querySelectorAll(".stage-tab");

  stageTabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      const key = tab.getAttribute("data-screen");
      const item = SCREENS[key];
      if (!item || !stageImg) return;
      stageTabs.forEach((t) => t.classList.remove("active"));
      tab.classList.add("active");
      stageImg.classList.add("fading");
      setTimeout(() => {
        stageImg.src = item.src;
        stageImg.alt = item.alt;
        if (stageLabel) stageLabel.textContent = item.title;
        if (stageBadge) stageBadge.textContent = item.badge;
        stageImg.classList.remove("fading");
      }, 120);
    });
  });

  // CLI tab switchers
  document.querySelectorAll(".cli-tabs").forEach((groupEl) => {
    const group = groupEl.getAttribute("data-group");
    const target = document.getElementById(`cmd-${group}`);
    const tabs = groupEl.querySelectorAll(".cli-tab");
    tabs.forEach((btn) => {
      btn.addEventListener("click", () => {
        const cmdKey = btn.getAttribute("data-cmd");
        const val = COMMANDS[group]?.[cmdKey];
        if (!val || !target) return;
        tabs.forEach((t) => t.classList.remove("active"));
        btn.classList.add("active");
        target.textContent = val;
      });
    });
  });

  // Copy command buttons
  document.querySelectorAll(".copy-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const id = btn.getAttribute("data-copy");
      const target = id ? document.getElementById(id) : null;
      if (!target) return;
      const text = target.textContent || "";
      try {
        await navigator.clipboard.writeText(text);
      } catch {
        const ta = document.createElement("textarea");
        ta.value = text;
        ta.style.position = "fixed";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        document.execCommand("copy");
        document.body.removeChild(ta);
      }
      const prevHtml = btn.innerHTML;
      btn.classList.add("copied");
      btn.innerHTML =
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>';
      setTimeout(() => {
        btn.classList.remove("copied");
        btn.innerHTML = prevHtml;
      }, 1400);
    });
  });

  // Escape closes menus
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      if (langMenu && langTrigger) {
        langMenu.classList.remove("open");
        langTrigger.setAttribute("aria-expanded", "false");
      }
      if (mobileDrawer && mobileBtn) {
        mobileDrawer.classList.remove("open");
        mobileBtn.setAttribute("aria-expanded", "false");
      }
    }
  });

  // Scroll reveal
  const reveals = document.querySelectorAll(".reveal");
  if ("IntersectionObserver" in window) {
    const observer = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (entry.isIntersecting) {
            entry.target.classList.add("is-visible");
            observer.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.08, rootMargin: "0px 0px -40px 0px" },
    );
    reveals.forEach((el) => observer.observe(el));
  } else {
    reveals.forEach((el) => el.classList.add("is-visible"));
  }
})();
