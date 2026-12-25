import { issuer, sso } from "./session.js";
// Web-only persistence. The native collaboration client remains an independent mode.
const $ = (id) => document.getElementById("openlark-" + id);
const headers = { "X-OpenLark-Client": "web" };
const base = "/api/cloud/";
const secure = location.protocol === "https:";

async function api(path, options = {}) {
  const res = await fetch(base + path, {
    ...options,
    headers: { ...headers, ...options.headers },
    credentials: "same-origin",
    cache: "no-store",
    redirect: "error",
    signal: AbortSignal.timeout(path.startsWith("files") ? 120000 : 30000),
  });
  if (!res.ok) throw Object.assign(new Error("Cloud API " + res.status), { status: res.status });
  return res;
}

export async function openCloud() {
  if (!secure) throw new Error("HTTPS required");
  let session;
  try {
    session = await (await api("session")).json();
  } catch (e) {
    if (e.status === 401) return null;
    throw e;
  }
  if (!session.account) return null;
  headers["X-OpenLark-Account"] = session.account;
  if (await sso("check", session.account) !== "active") {
    await api("logout", { method: "POST" });
    return null;
  }
  const saved = await (await api("snapshot")).json();
  if (!Number.isSafeInteger(saved.revision) || saved.revision < 0 ||
      (saved.revision > 0 && !saved.snapshot)) throw new Error("Invalid cloud workspace");
  return { ...saved, ...session };
}

function download(blob, name) {
  const a = document.createElement("a");
  a.download = name;
  a.href = URL.createObjectURL(blob);
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 30000);
}

function setupFiles(refreshQuota, retrySave) {
  const fileInput = $("upload");
  const dialog = $("attachments");
  const list = $("file-list");
  const notice = $("file-notice");
  const failed = (e) => {
    if (e.status === 507) { notice.textContent = "空间已满，请删除不再需要的附件。"; return; }
    notice.textContent = e.status === 401 ? "请重新登录" : "附件操作失败，请稍后重试";
  };
  const render = async () => {
    list.replaceChildren();
    notice.textContent = "正在读取附件…";
    const files = await (await api("files")).json();
    notice.textContent = files.length ? "" : "还没有附件";
    for (const file of files) {
      const row = document.createElement("li");
      const get = document.createElement("button");
      get.type = "button";
      get.textContent = file.name;
      get.title = file.name;
      const path = "files/" + encodeURIComponent(file.id);
      get.onclick = async () => {
        try { download(await (await api(path)).blob(), file.name); }
        catch (e) { failed(e); }
      };
      const size = document.createElement("span");
      size.textContent = Math.ceil(file.size / 1024) + " KB";
      const remove = document.createElement("button");
      remove.type = "button";
      remove.textContent = "删除";
      remove.onclick = async () => {
        if (!confirm("永久删除附件「" + file.name + "」？")) return;
        try {
          await api(path, { method: "DELETE" });
          await refreshQuota();
          await render();
          retrySave();
        } catch (e) { failed(e); }
      };
      row.append(get, size, remove);
      list.append(row);
    }
  };
  $("files-btn").onclick = () => {
    dialog.showModal();
    refreshQuota().catch(failed);
    render().catch(failed);
  };
  fileInput.onchange = async () => {
    const file = fileInput.files[0];
    if (!file) return;
    fileInput.value = "";
    if (file.size > 20 * 1024 * 1024) {
      notice.textContent = "每个附件最多 20 MB";
      return;
    }
    fileInput.disabled = true;
    notice.textContent = "正在上传…";
    try {
      await api("files", {
        method: "POST",
        headers: { "X-OpenLark-Name": encodeURIComponent(file.name), "Content-Type": "application/octet-stream" },
        body: file,
      });
      await refreshQuota();
      await render();
    } catch (e) { failed(e); }
    finally { fileInput.disabled = false; }
  };
}

export function bindCloud(host, cloud) {
  const status = $("status-text");
  const dot = $("status-dot");
  const initial = host.workspace_json();
  function capacity({ used, limit }) {
    const size = used < 1024 ? used + " B" : used < 1048576
      ? Math.ceil(used / 1024) + " KB" : (used / 1048576).toFixed(1) + " MB";
    const text = size + " / " + (limit / 1073741824) + " GB";
    $("capacity").textContent = text;
    $("usage").textContent = "已用 " + text + " · 文档与附件共用";
    $("storage").max = limit;
    $("storage").value = used;
  }
  const refreshQuota = async () => capacity(await (await api("quota")).json());
  capacity(cloud);
  for (const id of ["save-btn", "logout-btn", "files-btn"]) $(id).hidden = false;
  $("toggle-btn").textContent = "云空间";
  $("toggle-btn").title = cloud.name;
  const show = (str, ok) => {
    status.textContent = str;
    dot.className = ok ? "status-dot connected" : "status-dot connecting";
  };
  let revision = cloud.revision;
  let saved = revision ? initial : null;
  let busy = false, blocked = false, full = false, timer;
  const save = async () => {
    clearTimeout(timer);
    if (busy || blocked || full) return;
    const current = host.workspace_json();
    if (current === saved) return;
    busy = true;
    show("正在保存…", false);
    try {
      const res = await api("snapshot", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: '{"revision":' + revision + ',"snapshot":' + current + '}',
      });
      const result = await res.json();
      if (result.revision !== revision + 1) throw new Error("Invalid revision");
      revision = result.revision;
      saved = current;
      capacity(result);
      show("已保存到云端", true);
      if (host.workspace_json() !== saved) timer = setTimeout(save, 300);
    } catch (e) {
      full = e.status === 507;
      blocked = [409, 401, 413].includes(e.status);
      const msg = {
        409: "云端已有新版，请先导出再刷新",
        401: "登录已过期，请先导出再登录",
        413: "工作区过大，请导出备份",
        507: "1 GB 空间已满，请清理附件",
      };
      show(msg[e.status] || "保存失败，稍后重试", false);
    } finally { busy = false; }
  };
  const schedule = () => {
    full = false;
    clearTimeout(timer);
    timer = setTimeout(save, 1100);
  };
  for (const event of ["pointerup", "input", "keyup", "paste", "compositionend"]) {
    window.addEventListener(event, schedule);
  }
  setInterval(() => { if (!document.hidden) save(); }, 8000);
  document.addEventListener("visibilitychange", () => { if (document.hidden) save(); });
  window.addEventListener("beforeunload", (e) => {
    if (busy || saved !== host.workspace_json()) { e.preventDefault(); e.returnValue = true; }
  });
  window.addEventListener("pageshow", (e) => { if (e.persisted) location.reload(); });
  $("save-btn").onclick = () => { full = false; save(); };
  let leaving = false;
  const leave = async (reason) => {
    if (leaving) return;
    leaving = true;
    blocked = true;
    // Discard the local authenticated view as soon as the SSO account changes.
    document.getElementById("openlark-stage").hidden = true;
    try { await api("logout", { method: "POST" }); }
    catch (e) {
      if (e.status !== 401) {
        document.getElementById("openlark-stage").hidden = false;
        show("会话同步失败，请刷新", false);
        leaving = false;
        return;
      }
    }
    saved = host.workspace_json();
    location.replace(reason === "changed" ? "/" : "/?cloud=signed-out");
  };
  let checking = false;
  const check = async () => {
    if (checking || leaving || document.hidden) return;
    checking = true;
    try {
      const session = await (await api("session")).json();
      if (session.account !== cloud.account) {
        saved = host.workspace_json();
        location.replace("/");
        return;
      }
      const state = await sso("check", cloud.account);
      if (state !== "active") await leave(state);
    } catch { show("无法验证账号，正在重试", false); }
    finally { checking = false; }
  };
  window.addEventListener("focus", check);
  document.addEventListener("visibilitychange", check);
  setInterval(check, 30000);
  $("logout-btn").onclick = async () => {
    await save();
    if (busy) return;
    if (saved !== host.workspace_json() && !confirm("尚有修改未保存，确定退出并放弃修改？")) return;
    try {
      const state = await sso("logout", cloud.account);
      await leave(state);
    } catch { show("ZSeven 退出失败，请重试", false); }
  };
  setupFiles(refreshQuota, () => { full = false; save(); });
  $("capacity").onclick = () => $("files-btn").click();
  show("已连接云空间", true);
  if (!revision) save();
  return (action) => {
    if (action === "sync") { $("save-btn").click(); check(); }
    if (action === "logout") $("logout-btn").click();
    if (action === "files") $("files-btn").click();
    if (action === "account") location.assign(issuer + "/account");
  };
}
