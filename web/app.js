import { editorURL, mountShell, takeSession } from "./home-assets.js";
import { initLanguage, t } from "./language.js";
import { openShare } from "./share.js";
import { command, openCloud, bindCloud, readWorkspace } from "./cloud.js";
import { accountPanel } from "./account.js";
import { mountHome } from "./home.js";
import { scheduleWarmup } from "./editor-warmup.js";

const $ = (id) => document.getElementById(id);
function progressBox() {
  const box = $("loading-editor");
  const meter = $("load-progress");
  const retry = $("load-retry");
  const preview = $("open-preview");
  const back = $("load-back");
  let reveal;
  function hide() {
    clearTimeout(reveal);
    box.hidden = true;
    preview.replaceChildren();
    retry.onclick = back.onclick = null;
  }
  return {
    show(label, cancel) {
      hide();
      // Warm navigation usually finishes inside this interval.
      reveal = setTimeout(() => { box.hidden = false; }, 220);
      retry.hidden = preview.hidden = true;
      preview.replaceChildren();
      meter.hidden = false;
      meter.removeAttribute("value");
      $("load-title").textContent = label;
      $("load-percent").textContent = "";
      back.textContent = t("取消");
      back.onclick = () => {
        cancel();
        hide();
      };
    },
    progress(percent) {
      if (meter.hidden) return;
      meter.value = percent;
      $("load-percent").textContent = percent >= 100 ? t("正在渲染") : percent + "%";
    },
    preview(text) {
      if (!text?.trim()) return;
      preview.textContent = text.slice(0, 1200);
      preview.hidden = false;
    },
    error(message, again) {
      clearTimeout(reveal);
      box.hidden = false;
      meter.hidden = true;
      retry.hidden = !again;
      retry.onclick = again;
      back.textContent = t("关闭");
      back.onclick = hide;
      $("load-title").textContent = message;
      $("load-percent").textContent = "";
    },
    hide,
    hideProgress() {
      if (!meter.hidden) hide();
    },
  };
}

async function start() {
  const splash = $("openlark-boot");
  const label = splash.querySelector("span");
  if (location.hash.startsWith("#share=")) {
    await initLanguage();
    return openShare(location.hash.slice(7));
  }
  window.addEventListener("hashchange",()=>{
    if(location.hash.startsWith("#share="))location.reload();
  });
  const [cloud] = await Promise.all([openCloud(takeSession()), initLanguage()]);
  if (!cloud) {
    const reason = new URLSearchParams(location.search).get("cloud");
    if (!["signed-out", "login-failed"].includes(reason)) {
      label.textContent = t("正在前往 ZSeven 登录…");
      location.replace("/api/cloud/login");
      return;
    }
    label.textContent = reason === "signed-out" ? t("已退出登录") : t("登录未完成，请重试");
    $("openlark-progress").hidden = true;
    const retry = $("openlark-retry");
    retry.href = "/api/cloud/login";
    retry.textContent = t("使用 ZSeven 登录");
    retry.hidden = false;
    return;
  }
  const loader = progressBox();
  const profile = accountPanel(cloud, () => {
    if (window.__openlarkHost) {
      window.__openlarkHost.launch("spaces", "");
      window.dispatchEvent(new Event("openlark-redraw"));
    } else enter({ action: "spaces", value: "", view: "home", label: t("切换工作区") });
  });
  const ui = bindCloud(cloud, profile);
  let version = 0;
  let entering = false;
  async function enter(selection) {
    if (entering || !ui.active()) return;
    const id = ++version;
    const current = () => version === id && ui.active();
    loader.show(selection.label || t("打开编辑器"), () => {
      ++version;
    });
    if (cloud.changes && selection.view==="doc" && selection.action==="open") {
      command("preview",{id:Number(selection.value)}).then(({text})=>{
        if(current() && !window.__openlarkHost)loader.preview(text);
      }).catch(()=>{});
    }
    const data = readWorkspace().then((workspace) => {
      if (current() && selection.view === "doc" && selection.action === "open") {
        const doc = workspace.snapshot?.docContents.find(
          (c) => String(c.docId) === selection.value,
        );
        loader.preview(doc?.markdown);
      }
      return workspace;
    });
    const editor = import(editorURL).then(async (module) => {
      if (current())
        await module.prepare(selection.view, (n) => {
          if (current()) loader.progress(n);
        });
      return module;
    });
    try {
      const [module, loaded] = await Promise.all([editor, data]);
      await ui.waitForChanges();
      const workspace = loaded.revision < cloud.revision ? await readWorkspace() : loaded;
      if (!current()) return;
      entering = true;
      await module.openEditor(
        { ...workspace, name: cloud.name },
        selection,
        ui,
        profile,
        loader,
        current,
      );
    } catch (e) {
      if (!current()) return;
      const stale = String(e.message).includes("文件已变更");
      loader.error(
        stale ? e.message : t("加载失败，请检查网络和图形加速设置"),
        stale ? () => location.reload() : () => enter(selection),
      );
    } finally {
      entering = false;
    }
  }
  const home = $("openlark-home");
  mountHome(home, cloud, enter, ui);
  profile.refresh();
  splash.remove();
  performance.mark("openlark-home-ready");
  scheduleWarmup({ home, active: ui.active, load: () => import(editorURL) });
}
if (mountShell()) start().catch(() => {
  $("openlark-progress").hidden = true;
  $("openlark-retry").hidden = false;
  $("openlark-boot").querySelector("span").textContent = t("暂时无法打开云空间，请重试。");
});
