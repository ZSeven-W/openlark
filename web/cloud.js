import { exportArchive } from "./migration.js";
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
  // The session cookie and account header protect the index. Only present
  // it once the SSO frame has confirmed this is still the same account.
  const [state, index] = await Promise.all([
    sso("check", session.account),
    api("snapshot?view=home").then((r) => r.json()),
  ]);
  if (state !== "active") {
    await api("logout", { method: "POST" });
    return null;
  }
  // A rolling deployment can still have a storage node on the old response.
  const { revision, used, limit, memoryCount } = index;
  const docs = index.docs ?? index.snapshot?.docs ?? (revision === 0 ? [] : null);
  if (!Array.isArray(docs)) throw new Error("Invalid workspace directory");
  return {
    ...session,
    revision,
    used,
    limit,
    memoryCount,
    docs,
    workspaces: index.workspaces ?? index.snapshot?.workspaces ?? [],
  };
}

export async function readWorkspace() {
  const saved = await (await api("snapshot")).json();
  if (
    !Number.isSafeInteger(saved.revision) ||
    saved.revision < 0 ||
    (saved.revision > 0 && !saved.snapshot)
  )
    throw new Error("Invalid cloud workspace");
  return saved;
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
    if (e.status === 507) {
      notice.textContent = "空间已满，请删除不再需要的附件。";
      return;
    }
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
        try {
          download(await (await api(path)).blob(), file.name);
        } catch (e) {
          failed(e);
        }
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
        } catch (e) {
          failed(e);
        }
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
        headers: {
          "X-OpenLark-Name": encodeURIComponent(file.name),
          "Content-Type": "application/octet-stream",
        },
        body: file,
      });
      await refreshQuota();
      await render();
    } catch (e) {
      failed(e);
    } finally {
      fileInput.disabled = false;
    }
  };
}

export function bindCloud(cloud, profile) {
  let host,
    busy = false,
    blocked = false,
    full = false,
    timer,
    revision,
    saved;
  const status = $("status-text");
  const dot = $("status-dot");
  const changed = () => host && saved !== host.workspace_json();
  function capacity({ used, limit }) {
    profile.capacity(used, limit);
    const size =
      used < 1024
        ? used + " B"
        : used < 1048576
          ? Math.ceil(used / 1024) + " KB"
          : (used / 1048576).toFixed(1) + " MB";
    const text = size + " / " + limit / 1073741824 + " GB";
    $("capacity").textContent = text;
    const meter = document.getElementById("sidebar-usage");
    meter.max = limit;
    meter.value = used;
    $("usage").textContent = "已用 " + text + " · 文档与附件共用";
    $("storage").max = limit;
    $("storage").value = used;
  }
  const refreshQuota = async () => capacity(await (await api("quota")).json());
  capacity(cloud);
  for (const id of ["save-btn", "logout-btn", "files-btn"]) $(id).hidden = false;
  $("toggle-btn").onclick = () => {
    const closed = $("toolbar").classList.toggle("collapsed");
    $("toggle-btn").setAttribute("aria-expanded", String(!closed));
  };
  $("save-btn").hidden = true;
  $("export-btn").hidden = true;
  $("export-btn").onclick = () => {
    if (host)
      download(
        new Blob([host.export_active_json()], { type: "application/json" }),
        "openlark-active-export.json",
      );
  };
  $("toggle-btn").textContent = "云空间";
  $("toggle-btn").title = cloud.name;
  const show = (str, ok) => {
    status.textContent = str;
    if (ok) document.getElementById("save-warning").hidden = true;
    dot.className = ok ? "status-dot connected" : "status-dot connecting";
  };

  const save = async () => {
    clearTimeout(timer);
    if (!host || busy || blocked || full) return;
    const current = host.workspace_json();
    if (current === saved) return;
    busy = true;
    show("正在保存…", false);
    try {
      const res = await api("snapshot", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: '{"revision":' + revision + ',"snapshot":' + current + "}",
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
      const warning = document.getElementById("save-warning");
      warning.textContent = msg[e.status] || "保存失败，稍后重试";
      warning.hidden = false;
      show(warning.textContent, false);
    } finally {
      busy = false;
    }
  };
  const schedule = () => {
    if (!host) return;
    full = false;
    clearTimeout(timer);
    timer = setTimeout(save, 1100);
  };
  for (const event of ["pointerup", "input", "keyup", "paste", "compositionend"]) {
    window.addEventListener(event, schedule);
  }
  setInterval(() => {
    if (!document.hidden) save();
  }, 8000);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) save();
  });
  window.addEventListener("beforeunload", (e) => {
    if (busy || changed()) {
      e.preventDefault();
      e.returnValue = true;
    }
  });
  window.addEventListener("pageshow", (e) => {
    if (e.persisted) location.reload();
  });
  $("save-btn").onclick = () => {
    full = false;
    save();
  };
  const migrate = $("migration-btn");
  migrate.onclick = async () => {
    if (!host || busy || blocked || changed()) {
      alert("请等待同步完成并处理保存冲突后再导出。");
      return;
    }
    if (!confirm("导出工作区和全部云附件？迁移包未加密，请妥善保管。自建服务器可使用 openlark-server --import-cloud 导入。")) return;
    const rev = revision;
    migrate.disabled = true;
    try {
      await exportArchive(api, saved, rev,
        () => !leaving && !blocked && !changed() && rev === revision,
        download, (n, count) => show(`正在导出 ${n}/${count}`, false));
      show("迁移包已导出", true);
    } catch (err) {
      if (err.name !== "AbortError") alert("导出未完成。请检查网络与空间，并确认工作区和附件没有变动。");
      if (!blocked && !changed()) show("已连接云空间", true);
    } finally {
      migrate.disabled = false;
    }
  };
  let leaving = false;
  const leave = async (reason) => {
    if (leaving) return;
    leaving = true;
    blocked = true;
    // Discard the local authenticated view as soon as the SSO account changes.
    document.getElementById("openlark-stage").hidden = true;
    try {
      await api("logout", { method: "POST" });
    } catch (e) {
      if (e.status !== 401) {
        document.getElementById("openlark-stage").hidden = false;
        show("会话同步失败，请刷新", false);
        leaving = false;
        return;
      }
    }
    saved = host?.workspace_json();
    location.replace(reason === "changed" ? "/" : "/?cloud=signed-out");
  };
  let checking = false;
  const check = async () => {
    if (checking || leaving || document.hidden) return;
    checking = true;
    try {
      const session = await (await api("session")).json();
      if (session.account !== cloud.account) {
        saved = host?.workspace_json();
        location.replace("/");
        return;
      }
      const state = await sso("check", cloud.account);
      if (state !== "active") await leave(state);
    } catch {
      show("无法验证账号，正在重试", false);
    } finally {
      checking = false;
    }
  };
  window.addEventListener("focus", check);
  document.addEventListener("visibilitychange", check);
  setInterval(check, 30000);
  let loggingOut = false;
  let updating;
  async function waitForChanges() {
    if (updating) await updating;
  }
  const logout = async () => {
    if (loggingOut || leaving) return;
    loggingOut = true;
    document.body.classList.add("signing-out");
    try {
      // Serialize a pending write with logout, including any edits queued
      // while the earlier write was in flight.
      await waitForChanges();
      while (busy) await new Promise((done) => setTimeout(done, 60));
      await save();
      if (changed() && !confirm("尚有修改未保存，确定退出并放弃修改？")) return;
      const state = await sso("logout", cloud.account);
      await leave(state);
    } catch {
      show("ZSeven 退出失败，请重试", false);
    } finally {
      document.body.classList.remove("signing-out");
      loggingOut = false;
    }
  };
  $("logout-btn").onclick = logout;
  setupFiles(refreshQuota, () => {
    full = false;
    save();
  });
  $("capacity").onclick = () => $("files-btn").click();
  show("已连接云空间", true);
  function action(name) {
    if (name === "sync") {
      $("save-btn").click();
      check();
    }
    if (name === "logout") logout();
    if (name === "files") $("files-btn").click();
    if (name === "account") location.assign(issuer + "/account");
    if (name === "profile") profile.open();
  }
  return {
    action,
    capacity,
    waitForChanges,
    flag(...args) {
      updating = changeFlags(...args).finally(() => {
        updating = null;
      });
      return updating;
    },
    active: () => !leaving && !loggingOut,
    attach(editor, workspace, baseline) {
      host = editor;
      revision = workspace.revision;
      saved = baseline;
      capacity(workspace);
      $("save-btn").hidden = false;
      $("export-btn").hidden = false;
      if (changed()) save();
    },
  };
}

// Lightweight directory actions still use the same authenticated revision check
// as the editor. Never send the metadata projection as a workspace replacement.
async function changeFlags(index, ids, flag, value) {
  if (!["pinned", "starred", "trashed"].includes(flag)) throw new Error("Unsupported change");
  const { snapshot, revision } = await readWorkspace();
  if (!snapshot || revision !== index.revision) throw new Error("Workspace changed");
  const selected = new Set(ids);
  for (const doc of snapshot.docs) {
    if (!selected.has(String(doc.id))) continue;
    doc[flag] = value;
    if (flag === "trashed") {
      doc.deletedAt = value ? new Date().toISOString() : null;
      if (value) doc.pinned = false;
    }
  }
  const reply = await api("snapshot", {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ snapshot, revision }),
  });
  return { ...(await reply.json()), docs: snapshot.docs };
}
