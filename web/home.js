import { command as workspaceCommand } from "./cloud.js";
import { markURL } from "./home-assets.js";
import { localize, t } from "./language.js";
import { icon } from "./icons.js";

const types = {
  doc: "云文档",
  sheet: "电子表格",
  base: "多维表格",
  slides: "幻灯片",
  board: "画板",
  folder: "文件夹",
};
const sections = {
  home: "主页",
  folder: "云盘",
  wiki: "知识库",
  design: "设计稿",
  ai: "知识库 AI 问答",
  recent: "最近访问",
  star: "收藏",
  org: "组织架构",
  trash: "回收站",
};
const tabs = {
  recent: "最近访问",
  updated: "最近更新",
  mine: "我创建的",
  shared: "与我共享",
  star: "收藏",
};
const esc = (s) =>
  String(s ?? "").replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
  );
const glyph = (kind) =>
  `<span class="file-glyph f-${kind in types ? esc(kind) : "doc"}">${icon(kind in types ? kind : "doc", 15)}</span>`;
const tool = (key, label, symbol, active = false) =>
  `<button class="tool ${active ? "is-on" : ""}" type="button" data-event="${key}" title="${esc(t(label))}" aria-label="${esc(t(label))}">${icon(symbol, 16)}</button>`;

export function mountHome(root, cloud, enter, ui) {
  const refreshLanguage = () => {
    const fresh = root.cloneNode(false);
    root.dispatchEvent(new Event("exit-home"));
    root.replaceWith(fresh);
    mountHome(fresh, cloud, enter, ui);
    window.dispatchEvent(new Event("openlark-avatar"));
  };
  window.addEventListener("openlark-home-language", refreshLanguage, { once: true });
  root.addEventListener("exit-home", () => window.removeEventListener("openlark-home-language", refreshLanguage), { once:true });
  const $ = (sel) => root.querySelector(sel);
  const workspace = cloud.workspaces[0]?.name || cloud.name;
  const nav = (keys) =>
    keys.map((k) => `<button data-nav="${k}">${icon(k)}${sections[k]}</button>`).join("");
  const dropdown = Object.entries(types)
    .map(([key, name]) => `<button data-create="${key}">${glyph(key)}${name}</button>`)
    .join("");
  const card = (id, symbol, name, info) => `<button class="quick" data-event="${id}">
    <i>${icon(symbol, 21)}</i><span><b>${name}</b><small>${info}</small></span>
    ${id === "new" ? icon("down", 14) : ""}</button>`;
  root.innerHTML = `
    <aside class="rail">
      <header><img src="${markURL}" alt="" width="24" height="24"><b>云文档</b>${tool("fold", "收起侧栏", "menu")}</header>
      <div class="rail-search"><label>${icon("search", 15)}<input placeholder="搜索" type="search" aria-label="搜索文档"><kbd>⌘ K</kbd></label>
        ${tool("new", "新建", "plus")}</div>
      <nav>
        ${nav(["home", "folder", "wiki", "design", "ai"])}
        <button data-event="hub">${icon("wiki")}${t("知识中枢")}</button>
        <button data-event="projects">${icon("grid")}${t("工作台")}</button><hr>${nav(["recent", "star"])}
        <div class="rail-docs"></div>${nav(["org", "trash"])}
      </nav>
      <footer>
        <div class="rail-person">
          <button data-event="profile" title="账号与安全"><span data-avatar></span><b></b>${icon("down", 13)}</button>
          <button data-event="server" class="online">已连接</button>
        </div>
        <div class="rail-tools">${tool("files", "云空间附件", "cloud")}${tool("profile", "账号与安全", "shield")}
          ${tool("language", "界面语言", "globe")}${tool("theme", "切换主题", "moon")}${tool("settings", "设置", "settings")}
          <button data-event="logout" class="direct-logout" aria-label="退出登录" title="退出登录">${icon("logout", 15)}退出登录</button>
        </div>
      </footer>
    </aside>
    <button class="rail-cover" data-event="fold" aria-label="关闭菜单"></button>
    <main>
      <div class="home-top">${tool("fold", "展开侧栏", "menu")}
        <div><h1>主页</h1><small></small></div>
        <button class="ask" data-event="ask">${icon("ai", 15)} AI 融合问答</button>
        <button class="mobile-me" data-event="profile" aria-label="账号与安全"><span data-avatar></span></button>
      </div>
      <div class="quick-grid">
        ${card("new", "plus", "新建", "新建文档、表格或画板")}
        ${card("files", "cloud", "云空间附件", "上传、下载和管理文件")}
        ${card("templates", "grid", "模板库", "选择结构化模板快速开始")}
        ${card("memory", "wiki", "知识库与记忆", Number(cloud.memoryCount || 0) + " " + esc(t("记忆")) + " · PageIndex")}
      </div>
      <section class="pins"></section>
      <div class="list-tools">
        <div class="tabs">${Object.entries(tabs)
          .map(([k, t]) => `<button data-tab="${k}">${t}</button>`)
          .join("")}</div>
        <div class="view-buttons">
          <select aria-label="筛选文档类型"><option value="">所有类型</option>${Object.entries(
            types,
          )
            .slice(0, -1)
            .map(([k, t]) => `<option value="${k}">${t}</option>`)
            .join("")}</select>
          ${tool("list", "列表视图", "list", true)}${tool("grid", "网格视图", "grid")}
        </div>
      </div>
      <div class="batch" hidden></div><section class="docs"></section>
      <div class="notice" role="status" hidden></div>
    </main>
    <div class="new-menu" hidden>${dropdown}</div>`;
  localize(root);
  const search = $("input"),
    menu = $(".new-menu"),
    results = $(".docs");
  $(".rail-person b").textContent = cloud.name;
  const selected = new Set();
  let section = "home",
    tab = "recent",
    grid = false,
    limit = 60,
    pending = false,
    collapsed = false;
  let queryVersion = 0, debounce, hits = new Map();
  search.placeholder=t("搜索标题、正文和单元格");
  $("kbd").textContent = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘ K" : "Ctrl K";
  const pick = (id) => cloud.docs.find((d) => String(d.id) === id);
  function open(action, value, view, label) {
    if (pending) return;
    enter({ action, value: String(value), view, label, locator:action==="open"?hits.get(String(value))?.locator:null });
  }
  const fileLink = (d, cls) =>
    `<button class="${cls}" data-open="${d.id}" title="${esc(d.title)}">${glyph(d.kind)}<span>${esc(d.title)}</span></button>`;
  function draw() {
    const docs = cloud.docs.filter((d) => !d.trashed && d.kind !== "folder");
    const pins = docs.filter((d) => d.pinned);
    $(".home-top h1").textContent = t(sections[section]);
    $(".home-top small").textContent =
      `${workspace} · ${docs.length} ${t("文档")} · ${cloud.memoryCount ?? 0} Noema ${t("记忆")}`;
    $(".quick-grid").hidden = section !== "home";
    for (const el of root.querySelectorAll("[data-nav]"))
      el.classList.toggle("selected", el.dataset.nav === section);
    const railLinks = (items) =>
      items
        .slice(0, 45)
        .map((d) => fileLink(d, "rail-link"))
        .join("");
    $(".rail-docs").innerHTML = `
      <details open><summary>${esc(t("置顶文档"))} · ${pins.length}</summary>${railLinks(pins) || `<small>${esc(t("暂无置顶文档"))}</small>`}</details>
      <details open><summary>${esc(t("我的文档库"))}</summary>${railLinks(cloud.docs.filter((d) => !d.trashed))}</details>`;
    $(".pins").hidden = section !== "home" || !pins.length;
    $(".pins").innerHTML =
      `<button class="pin-label" data-event="collapse">${icon(collapsed ? "right" : "down", 14)} ${esc(t("置顶文档"))} <span>${pins.length}</span></button>
      <div class="pin-list" ${collapsed ? "hidden" : ""}>${pins
        .slice(0, 6)
        .map(
          (d) => `<div data-id="${d.id}">
        <button data-open="${d.id}">${glyph(d.kind)}<span>${esc(d.title)}<small>${esc(d.location)} · ${esc(d.updatedAt)}</small></span></button>
        ${tool("pin", "取消置顶", "close")}</div>`,
        )
        .join("")}</div>`;
    drawList();
  }
  function drawList() {
    const q = search.value.trim().toLocaleLowerCase();
    const kind = $("select").value;
    const docs = cloud.docs.filter(
      (d) =>
        !d.trashed &&
        (q || d.kind !== "folder") &&
        (!kind || d.kind === kind) &&
        (!q || hits.has(String(d.id)) || [d.title, d.creatorName, d.location].join(" ").toLocaleLowerCase().includes(q)) &&
        (tab !== "star" || d.starred) &&
        (tab !== "mine" || d.creatorName === cloud.name) &&
        (tab !== "shared" || d.creatorName !== cloud.name),
    );
    if(tab==="recent")docs.sort((a,b)=>(cloud.visits[b.id]||0)-(cloud.visits[a.id]||0));
    if (tab === "updated") docs.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
    for (const el of root.querySelectorAll("[data-tab]"))
      el.classList.toggle("selected", el.dataset.tab === tab);
    $('[data-event="list"]').classList.toggle("is-on", !grid);
    $('[data-event="grid"]').classList.toggle("is-on", grid);
    $(".batch").hidden = !selected.size;
    $(".batch").innerHTML =
      `${esc(t("已选择"))} ${selected.size}<button data-event="star">${esc(t("收藏"))}</button><button data-event="pin">${esc(t("置顶"))}</button>
      <button data-event="trash">${esc(t("移至回收站"))}</button><button data-event="clear">${esc(t("取消选择"))}</button>`;
    results.classList.toggle("as-grid", grid);
    if (!docs.length) {
      results.innerHTML = `<div class="empty">${icon(q ? "search" : "doc", 26)}<p>${q || kind ? esc(t("没有符合条件的文档")) : tab === "star" ? esc(t("还没有收藏的文档")) : tab === "recent" ? esc(t("还没有最近访问的文档")) : esc(t("暂无文档"))}</p>
        ${q || kind ? `<button data-event="reset">${esc(t("清除筛选"))}</button>` : `<button data-create="doc">＋ ${esc(t("新建文档"))}</button>`}</div>`;
      return;
    }
    const rows = docs.slice(0, limit);
    const mark = raw => {
      const i = raw.toLocaleLowerCase().indexOf(q);
      if (!q || i<0) return esc(raw);
      return esc(raw.slice(0,i))+"<mark>"+esc(raw.slice(i,i+q.length))+"</mark>"+esc(raw.slice(i+q.length));
    };
    const titleLink = d => {
      const h = hits.get(String(d.id));
      if (!q) return fileLink(d,"title-link");
      const text=h && h.locator!=="title" ? "<small>"+mark(h.snippet)+"</small>":"";
      return `<button class="title-link search-hit" data-open="${d.id}">${glyph(d.kind)}<span>${mark(d.title)}${text}</span></button>`;
    };
    results.innerHTML = `<div class="doc-list">
      <div class="doc-head"><input type="checkbox" aria-label="${esc(t("全选当前列表"))}" data-all ${rows.every((d) => selected.has(String(d.id))) ? "checked" : ""}><span>${esc(t("标题"))}</span>
        <span class="loc">${esc(t("位置"))}</span><span class="owner">${esc(t("所有者"))}</span><span class="created">${esc(t("创建时间"))}</span><span class="updated">${esc(t(tab==="recent"?"最近访问":"最近更新"))}</span><span>${esc(t("操作"))}</span>
      </div>
      ${rows
        .map(
          (d) => `<div class="doc-row" data-id="${d.id}">
        <input type="checkbox" aria-label="${esc(t("选择"))} ${esc(d.title)}" ${selected.has(String(d.id)) ? "checked" : ""}>
        ${titleLink(d)}<span class="loc">${esc(d.location)}</span><span class="owner">${esc(d.creatorName)}</span>
        <span class="created">${esc(d.createdAt)}</span><span class="updated">${esc(tab==="recent" ? (cloud.visits[d.id]?new Date(cloud.visits[d.id]).toLocaleString(document.documentElement.lang,{month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit"}):"—") : d.updatedAt)}</span>
        <div class="row-controls">${tool("star", d.starred ? "取消收藏" : "收藏", "star", d.starred)}
          ${tool("pin", d.pinned ? "取消置顶" : "置顶", "pin", d.pinned)}
          ${tool("rename", "重命名", "edit")}${tool("copy", "创建副本", "copy")}${tool("share", "分享", "share")}${tool("trash", "移至回收站", "trash")}
        </div></div>`,
        )
        .join("")}</div>
      ${docs.length > limit ? `<button class="more" data-event="more">${esc(t("加载更多"))}</button>` : ""}`;
  }
  function reset() {
    tab = "recent";
    section = "home";
    hits.clear(); ++queryVersion; clearTimeout(debounce);
    search.value = "";
    $("select").value = "";
    selected.clear();
    limit = 60;
    draw();
  }
  async function flags(event, id) {
    const flag = { star: "starred", pin: "pinned", trash: "trashed" }[event];
    const ids = id ? [id] : [...selected];
    if (pending || !ids.length) return;
    pending = true;
    root.setAttribute("aria-busy", "true");
    try {
      if (event === "trash") {
        let warning = "";
        if (cloud.hasReferences) {
          const { impacts } = await workspaceCommand("referenceImpact", {
            ids: ids.map(Number), revision: cloud.revision,
          });
          if (impacts.length) {
            const zh = document.documentElement.lang.startsWith("zh");
            const label = zh ? "以下引用将失去来源" : "These references will lose their source";
            const rows = impacts.slice(0, 10).map(({ title, location, owner }) =>
              [title, location, owner].map(s => String(s).replace(/[\r\n]/g, " ").slice(0, 60)).join(" · "));
            warning = label + " (" + impacts.length + ")\n" + rows.join("\n") + "\n\n";
          }
        }
        if (!root.isConnected || !confirm(warning + t("将所选文档移至回收站？"))) return;
      }
      const update = await ui.flag(cloud, ids, flag, !id || !pick(id)[flag]);
      Object.assign(cloud, update);
      ui.capacity(update);
      selected.clear();
      draw();
    } catch (e) {
      $(".notice").hidden = false;
      $(".notice").textContent =
        e.status === 507 ? t("云空间已满，请清理附件。") : t("目录已变更或网络中断，请刷新再试。");
    } finally {
      pending = false;
      root.removeAttribute("aria-busy");
    }
  }
  root.addEventListener("input", (e) => {
    if(e.target===search) {
      const ticket=++queryVersion;
      const query=search.value.trim();
      hits.clear();
      clearTimeout(debounce);
      if(query && cloud.changes) debounce=setTimeout(async()=>{
        try{
          const result=await ui.search(query);
          if(ticket!==queryVersion||search.value.trim()!==query||!root.isConnected)return;
          hits=new Map();
          for(const hit of result.hits)if(!hits.has(String(hit.docId)))hits.set(String(hit.docId),hit);
          drawList();
        }catch{
          if(ticket!==queryVersion)return;
          $(".notice").hidden=false;
          $(".notice").textContent=t("暂时仅显示标题匹配");
        }
      },220);
    }
    if (e.target === search || e.target.matches("select")) {
      selected.clear();
      limit = 60;
      drawList();
    }
    if (e.target.type === "checkbox") {
      const ids = e.target.hasAttribute("data-all")
        ? [...results.querySelectorAll("[data-id]")].map((x) => x.dataset.id)
        : [e.target.closest("[data-id]").dataset.id];
      ids.forEach((id) => (e.target.checked ? selected.add(id) : selected.delete(id)));
      drawList();
    }
  });
  root.addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    const { event, nav, tab: filter, open: id, create } = b.dataset;
    const row = b.closest("[data-id]")?.dataset.id;
    if (event === "hub") return open("projects", "notebooks", "projects", t("知识中枢"));
    if (event === "projects") return open("projects", "palette", "projects", t("工作台"));
    if (event === "fold") {
      root.classList.toggle("folded");
      return;
    }
    if (event === "new") {
      const rect = b.getBoundingClientRect();
      menu.hidden = !menu.hidden;
      menu.style.left = Math.max(8, Math.min(innerWidth - 194, rect.left)) + "px";
      menu.style.top = Math.max(8, Math.min(innerHeight - 286, rect.bottom + 5)) + "px";
      return;
    }
    menu.hidden = true;
    if (innerWidth <= 850) root.classList.remove("folded");
    if (nav) {
      if (["recent", "home", "star"].includes(nav)) {
        reset();
        section = nav;
        tab = nav === "star" ? "star" : "recent";
        draw();
        return;
      }
      const module = nav === "folder" ? "drive" : nav;
      return open("module", module, module, sections[nav]);
    }
    if (filter) {
      tab = filter;
      selected.clear();
      limit = 60;
      drawList();
      return;
    }
    if (id) {
      const d = pick(id);
      return open(
        "open",
        id,
        d.kind === "folder" ? "drive" : d.kind === "board" ? "whiteboard" : d.kind,
        d.title,
      );
    }
    if (create)
      return open(
        "create",
        create,
        create === "folder" ? "drive" : create === "board" ? "whiteboard" : create,
        t("新建") + " " + t(types[create]),
      );
    if (["pin", "star", "trash"].includes(event)) return flags(event, row);
    if (["rename", "copy", "share"].includes(event))
      return open(event, row, event === "share" ? pick(row).kind : "home", b.title);
    if (["profile", "logout", "files", "language"].includes(event)) return ui.action(event);
    if (event === "settings" || event === "server")
      return open("settings", event === "server" ? "connection" : "general", "home", t("设置"));
    if (["templates", "theme", "memory", "ask"].includes(event))
      return open(
        event,
        "",
        event === "memory" ? "wiki" : "home",
        b.title || b.querySelector("b")?.textContent || t("正在打开"),
      );
    if (event === "collapse") {
      collapsed = !collapsed;
      draw();
      return;
    }
    if (event === "reset") {
      reset();
      return;
    }
    if (event === "more") limit += 60;
    if (event === "clear") selected.clear();
    if (event === "list" || event === "grid") grid = event === "grid";
    drawList();
  });
  function dismiss(e) {
    if (!e.target.closest?.('.new-menu, [data-event="new"]')) menu.hidden = true;
  }
  function shortcuts(e) {
    if (document.querySelector("dialog[open]")) return;
    if ((e.ctrlKey || e.metaKey) && e.shiftKey && ["p", "j"].includes(e.key.toLowerCase())) {
      e.preventDefault();
      if (!e.repeat) open("projects", e.key.toLowerCase() === "j" ? "capture" : "palette", "projects", t("工作台"));
      return;
    }
    if (e.key==="Enter" && e.target===search && !e.isComposing) { results.querySelector("[data-open]")?.click();return; }
    if (e.key === "Escape") {
      menu.hidden = true;
      root.classList.remove("folded");
      search.blur();
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      root.classList.toggle("folded", innerWidth <= 850);
      search.focus();
    }
  }
  document.addEventListener("pointerdown", dismiss);
  document.addEventListener("keydown", shortcuts);
  root.addEventListener(
    "exit-home",
    () => {
      document.removeEventListener("pointerdown", dismiss);
      document.removeEventListener("keydown", shortcuts);
    },
    { once: true },
  );
  draw();
  root.hidden = false;
  root.dataset.homeReady = "";
}
