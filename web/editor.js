import init, { register_openlark_font, start_openlark_web } from "./pkg/openlark_hosts.js";
import { routes, sizes } from "./pkg/modules.js";
import { warmRoutes } from "./editor-warmup.js";
import { connectProjects } from "./project-host.js";
import manifest from "./pkg/cdn.js";
import { createAssetLoader } from "./static-assets.js";

const asset = createAssetLoader(manifest);
const quickEmoji = new Set(Array.from("👍🎉🚀❤️👀🔥😀😊😂🥳👏🙏✅✨💡⭐📌🎯💬😄🤔😍🤝📎📊"));
let moreEmoji;
function ensureEmoji(value) {
  if (moreEmoji || value==="") return;
  const symbols = value?.match(/[\p{Emoji_Presentation}\p{Extended_Pictographic}\u200d]|[0-9#*]\ufe0f?\u20e3/gu);
  if (value!==null && !symbols?.some(g => !quickEmoji.has(g))) return;
  moreEmoji = asset("fonts/noto-color-emoji.ttf", { priority: "low" })
    .then(r=> { if(!r.ok)throw new Error("emoji");return r.arrayBuffer(); })
    .then(bytes=>{register_openlark_font(new Uint8Array(bytes));window.dispatchEvent(new Event("openlark-redraw"));})
    .catch(()=>{moreEmoji=null;console.warn("Additional emoji unavailable")});
}

const parts = new Map();
const linked = new Set();
let preparation;
let watch;
const received = new Map();
function update(part, count) {
  received.set(part, count);
  if (!watch || !watch.parts.includes(part)) return;
  const loaded = watch.parts.reduce((total, name) => total + (received.get(name) || 0), 0);
  const total = watch.parts.reduce((sum, name) => sum + sizes[name], 0);
  watch.progress(Math.min(99, Math.floor(100 * loaded / total)));
}

function report(part, progress) {
  watch = { parts: part ? ["core", part] : ["core"], progress };
  update("core", received.get("core") || 0);
}

async function fetchPart(part) {
  update(part, 0);
  const response = await asset("pkg/" + part + ".wasm", {
    timeout: 240000,
    progress: (fraction) => update(part, Math.floor(sizes[part] * fraction)),
  });
  if (!response.ok) throw new Error("无法下载编辑器组件");
  // Verified edge downloads have already reported progress.
  if (!response.url) return response;
  const reader = response.clone().body.getReader();
  (async () => {
    let total = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.byteLength;
      update(part, total);
    }
  })().catch(() => {});
  return response;
}

function ensure(part) {
  if (!part) return Promise.resolve();
  if (!parts.has(part)) {
    const pending =
      part === "core"
        ? init({ module_or_path: fetchPart(part) })
        : Promise.all([ensure("core"), WebAssembly.compileStreaming(fetchPart(part))]).then(
            ([primary, module]) => WebAssembly.instantiate(module, { primary }),
          );
    parts.set(part, pending);
    pending.then(() => {
      linked.add(part);
      update(part, sizes[part]);
    }, () => {
      parts.delete(part);
      received.delete(part);
    });
  }
  return parts.get(part);
}

function runtime() {
  if (!preparation) {
    preparation = Promise.all([
      ensure("core"),
      asset("fonts/SourceHanSansCN-UI.otf", { timeout: 60000 }).then((r) => {
        if (!r.ok) throw new Error("无法加载字体");
        return r.arrayBuffer();
      }),
      asset("fonts/noto-color-emoji-ui.ttf", { timeout: 15000 })
        .then(r=>r.ok?r.arrayBuffer():null).catch(()=>null),
    ]).then(([, bytes, emoji]) => {
      register_openlark_font(new Uint8Array(bytes));
      if(emoji)register_openlark_font(new Uint8Array(emoji));
      else ensureEmoji(null);
    })
      .catch(error=>{preparation=null;throw error;});

  }
  return preparation;
}

export async function warmup(active) {
  await warmRoutes(routes, runtime, ensure, active);
  if (linked.size === Object.keys(sizes).length) performance.mark("openlark-modules-ready");
}

export async function prepare(view, progress) {
  report(routes[view], progress);
  const current = watch;
  try {
    await Promise.all([runtime(), ensure(routes[view])]);
    if (current === watch) progress(100);
  } finally {
    if (current === watch) watch = null;
  }
}

export async function openEditor(cloud, selection, ui, profile, loader, isCurrent) {
  const stage = document.getElementById("openlark-stage");
  const canvas = document.getElementById("openlark-canvas");
  const ime = document.getElementById("openlark-ime");
  const initial = cloud.snapshot ? JSON.stringify(cloud.snapshot) : undefined;
  ensureEmoji(initial);
  const host = await start_openlark_web(
    "openlark-canvas",
    location.origin,
    initial,
    cloud.name,
  );
  host.set_language(document.documentElement.lang || "zh-CN");
  let language = host.language();
  let suspended = false;
  const draw = () => {
    if (!host.render_frame()) throw new Error("无法绘制编辑器");
    const nextLanguage = host.language();
    if (nextLanguage !== language) {
      language = nextLanguage;
      ui.languageChanged(language);
    }
    profile.align(host);
  };
  try {
    await ui.rescue(host);
    if (!host.launch(selection.action, selection.value)) throw new Error("文件已变更，请刷新目录");
    if(selection.locator)host.evidence(Number(selection.value),selection.locator);
    await ensure(routes[host.view_key()]);
    if (!isCurrent()) {
      host.free();
      return;
    }
    draw();
  } catch (err) {
    host.free();
    throw err;
  }
  window.__openlarkHost = host;
  ui.attach(host, cloud);
  const home = document.getElementById("openlark-home");
  home.dispatchEvent(new Event("exit-home"));
  home.remove();
  profile.align(host);
  loader.hide();
  canvas.focus({ preventScroll: true });
  performance.mark("openlark-editor-ready");
  asset("fonts/SourceHanSansCN-Regular.otf", { priority: "low" })
    .then((r) => {
      if (!r.ok) throw new Error("font");
      return r.arrayBuffer();
    })
    .then((bytes) => {
      register_openlark_font(new Uint8Array(bytes));
      needsRender = true;
    })
    .catch(() => console.warn("Full CJK font unavailable"));

  let needsRender = true;
  const projectJobs = connectProjects(host, ui, () => { needsRender = true; });
  window.addEventListener("openlark-redraw", () => {
    needsRender = true;
  });
  let isComposing = false;

  const syncImeOverlay = () => {
    if (document.querySelector("dialog[open]") || suspended) return;
    const wants = host.wants_text_input();
    if (wants) {
      const rect = host.ime_cursor_rect();
      if (rect && rect.length === 4) {
        const canvasRect = canvas.getBoundingClientRect();
        ime.style.left = `${Math.max(0, canvasRect.left + rect[0])}px`;
        ime.style.top = `${Math.max(0, canvasRect.top + rect[1])}px`;
        ime.style.height = `${Math.max(16, rect[3])}px`;
      }
      if (
        document.activeElement !== ime &&
        !document.activeElement.closest(".ol-profile, #openlark-toolbar, #openlark-logout-btn")
      ) {
        ime.focus({ preventScroll: true });
      }
    } else if (document.activeElement === ime) {
      ime.blur();
      canvas.focus({ preventScroll: true });
    }
  };

  const syncSize = () => {
    const rect = stage.getBoundingClientRect();
    const w = Math.max(1, rect.width || window.innerWidth);
    const h = Math.max(1, rect.height || window.innerHeight);
    const dpr = Math.max(1, window.devicePixelRatio || 1);
    host.resize(w, h, dpr);
    needsRender = true;
  };

  const resizeObserver = new ResizeObserver(() => syncSize());
  resizeObserver.observe(stage);
  window.addEventListener("resize", syncSize);

  // Watch HiDPI / zoom DPR transitions across monitors
  let dprMedia = null;
  const watchDpr = () => {
    if (dprMedia) {
      dprMedia.removeEventListener("change", onDprChange);
    }
    dprMedia = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
    dprMedia.addEventListener("change", onDprChange);
  };
  const onDprChange = () => {
    syncSize();
    watchDpr();
  };
  watchDpr();
  syncSize();
  draw();

  // Pointer & wheel events
  canvas.addEventListener("pointerdown", (e) => {
    if (suspended) return;
    const rect = canvas.getBoundingClientRect();
    host.on_pointer_down(e.clientX - rect.left, e.clientY - rect.top);
    needsRender = true;
    syncImeOverlay();
  });
  canvas.addEventListener("pointermove", (e) => {
    if (suspended) return;
    const rect = canvas.getBoundingClientRect();
    host.on_pointer_move(e.clientX - rect.left, e.clientY - rect.top);
    if (e.buttons !== 0) {
      needsRender = true;
    }
  });
  canvas.addEventListener("pointerup", (e) => {
    if (suspended) return;
    const rect = canvas.getBoundingClientRect();
    host.on_pointer_up(e.clientX - rect.left, e.clientY - rect.top);
    const link = host.take_link();
    if (link) ui.link(host,link);
    needsRender = true;
    syncImeOverlay();
  });
  canvas.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      if (suspended) return;
      const rect = canvas.getBoundingClientRect();
      host.on_wheel(e.clientX - rect.left, e.clientY - rect.top, -e.deltaX, -e.deltaY);
      needsRender = true;
    },
    { passive: false },
  );

  // IME Composition & Text Input
  ime.addEventListener("compositionstart", () => {
    isComposing = true;
    host.set_preedit("");
    needsRender = true;
  });
  ime.addEventListener("compositionupdate", (e) => {
    isComposing = true;
    host.set_preedit(e.data || "");
    needsRender = true;
  });
  ime.addEventListener("compositionend", (e) => {
    isComposing = false;
    host.set_preedit("");
    const committed = e.data || ime.value || "";
    ime.value = "";
    if (committed) {
      ensureEmoji(committed);
      host.on_text_input(committed);
    }
    needsRender = true;
  });
  ime.addEventListener("input", () => {
    if (isComposing) return;
    const val = ime.value;
    if (val) {
      ime.value = "";
      ensureEmoji(val);
      host.on_text_input(val);
      needsRender = true;
    }
  });

  // Clipboard Paste
  const handlePaste = (e) => {
    if (document.querySelector("dialog[open]") || suspended) return;
    const text = e.clipboardData ? e.clipboardData.getData("text/plain") : "";
    if (text) {
      e.preventDefault();
      ensureEmoji(text);
      if (!host.project_paste(text)) host.on_text_input(text);
      needsRender = true;
    }
  };
  window.addEventListener("paste", handlePaste);

  // Full Keyboard + Modifiers
  const APP_SHORTCUT_KEYS = new Set([
    "s",
    "k",
    "j",
    "z",
    "y",
    "t",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
  ]);
  window.addEventListener("keydown", (e) => {
    if (document.querySelector("dialog[open]") || suspended) return;
    if (e.target.closest?.(".ol-profile, #openlark-toolbar, #openlark-logout-btn") && ["Enter", " "].includes(e.key))
      return;
    if (isComposing || e.isComposing || e.keyCode === 229) return;

    const hasMod = e.ctrlKey || e.metaKey || e.altKey;
    const lower = (e.key || "").toLowerCase();

    // Let native paste event deliver clipboard text cleanly
    if ((e.ctrlKey || e.metaKey) && lower === "v") {
      return;
    }

    if (
      (hasMod && APP_SHORTCUT_KEYS.has(lower)) ||
      ((e.ctrlKey || e.metaKey) && e.shiftKey && lower === "p") ||
      (e.key === "Enter" && document.activeElement === ime) ||
      e.key === "Tab" ||
      e.key === "Backspace" ||
      e.key === "ArrowUp" ||
      e.key === "ArrowDown" ||
      e.key === "ArrowLeft" ||
      e.key === "ArrowRight"
    ) {
      e.preventDefault();
    }

    // When IME textarea is focused and typing plain printable characters, let `input` deliver text
    const isPrintable = e.key && e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey;
    if (document.activeElement === ime && isPrintable) {
      return;
    }

    host.on_key_event(e.key, e.shiftKey, e.ctrlKey, e.altKey, e.metaKey);
    needsRender = true;
    syncImeOverlay();
  });

  // A click/key handler may change routes. Never call an unloaded renderer.
  let previous = host.view_key();
  const tick = async () => {
    const syncedCount = host.poll_sync();
    projectJobs();
    const link=host.take_link();
    if(link) ui.link(host,link);
    const report = host.take_feedback();
    if (report) ui.sendFeedback(host, report);
    const action = host.take_web_action();
    if (action) ui.action(action);
    const view = host.view_key();
    if (syncedCount > 0 || needsRender || view !== previous) {
      if (view !== previous && routes[view] && !linked.has(routes[view])) {
        suspended = true;
        try {
          loader.show("加载组件", () => {
            host.switch_module(previous);
          });
          await prepare(view, loader.progress);
        } catch {
          host.switch_module(previous);
          loader.error("组件加载失败，已返回上一页");
        } finally {
          suspended = false;
          loader.hideProgress();
        }
      }
      previous = host.view_key();
      draw();
      needsRender = false;
      syncImeOverlay();
    }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}
