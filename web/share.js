import { markURL } from "./home-assets.js";
import { t } from "./language.js";

// Content is always plain text. Shared documents must never run Markdown HTML,
// load remote media or receive a workspace cookie.
export async function openShare(token) {
  if (token.startsWith("delivery.")) {
    const { openDelivery } = await import("./delivery-guest.js");
    return openDelivery(token.slice("delivery.".length), markURL);
  }
  const page = document.createElement("main");
  page.className = "shared-file";
  page.innerHTML = `<header><a href="/" rel="noreferrer"><img src="${markURL}" alt="">OpenLark</a>
    <span></span><button type="button" hidden>${t("保存")}</button></header>
    <article><form hidden><h1>${t("需要访问密码")}</h1>
      <input required type="password" autocomplete="off" maxlength="128" aria-label="${t("访问密码")}">
      <button>${t("打开")}</button></form>
      <h1 data-title></h1><p role="status"></p><pre hidden></pre>
      <textarea spellcheck="true" hidden aria-label="Markdown"></textarea>
    </article>`;
  document.body.replaceChildren(page);
  const $ = s => page.querySelector(s);
  const status = $("p"), pass = $("input"), form = $("form");
  const save = $("header button"), editor = $("textarea");
  let version, saved = "";
  window.addEventListener("hashchange", () => location.reload());
  const request = async patch => {
    const response = await fetch("/api/public/share", {
      method: "POST", credentials: "omit", redirect: "error", cache: "no-store",
      referrerPolicy: "no-referrer", signal: AbortSignal.timeout(30000),
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ token, password: pass.value, ...patch }),
    });
    if (!response.ok) throw response.status;
    return response.json();
  };
  function report(code) {
    status.textContent = t(({
      401: pass.value ? "密码不正确" : "需要访问密码",
      404: "链接已失效或已停止分享",
      409: "原文已更新，请复制修改后重新打开",
      413: "内容过大，无法保存",
      429: "操作频繁，请稍后重试",
    })[code] || "请求失败，请重试");
    if (code === 401 && !version) {
      form.hidden = false;
      pass.focus();
      if (!pass.value) status.textContent = "";
    }
  }
  async function load() {
    status.textContent = t("正在打开");
    try {
      const data = await request({});
      if (typeof data.text !== "string" || !data.version) throw 0;
      form.hidden = true;
      status.textContent = "";
      $("[data-title]").textContent = data.title;
      document.title = data.title + " · OpenLark";
      version = data.version;
      $("header span").textContent = data.editable ? "Markdown · " + t("可编辑") : t("只读");
      if (data.editable) {
        editor.hidden = save.hidden = false;
        editor.value = saved = data.text;
        save.disabled = true;
      } else {
        $("pre").textContent = data.text;
        $("pre").hidden = false;
      }
    } catch (code) { report(code); }
  }
  form.onsubmit = e => { e.preventDefault(); load(); };
  editor.oninput = () => { save.disabled = editor.readOnly || saved === editor.value; };
  window.addEventListener("beforeunload", e => {
    if (editor.value !== saved) { e.preventDefault(); e.returnValue = true; }
  });
  save.onclick = async () => {
    editor.readOnly = save.disabled = true;
    try {
      const result = await request({ text: editor.value, version });
      if (!result.version) throw 0;
      version = result.version;
      saved = editor.value;
      status.textContent = t("已保存到云端");
    } catch (code) { report(code); }
    finally { editor.readOnly = false; editor.oninput(); }
  };
  if (!/^[a-f0-9]{64}$/.test(token)) report(404);
  else await load();
}

export function syncWarning(message, retry, backup) {
  const box = document.getElementById("save-warning");
  const label = document.createElement("span");
  label.textContent = t(message);
  box.replaceChildren(label);
  for (const [name, fn] of [["重试", retry], ["导出副本", backup]]) {
    if (!fn) continue;
    const b = document.createElement("button");
    b.textContent = t(name);
    b.onclick = fn;
    box.append(b);
  }
  box.hidden = false;
  return () => { box.hidden = true; };
}
