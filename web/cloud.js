import { changeLanguage, currentLanguage, languagePicker, t } from "./language.js";
import { protect, forget, recover, prune } from "./drafts.js";
import { syncWarning } from "./share.js";
import { setupFiles } from "./attachments.js";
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
    signal: AbortSignal.timeout(path.startsWith("files") || path==="snapshot" ? 120000 : 30000),
  });
  if (!res.ok) throw Object.assign(new Error("Cloud API " + res.status), { status: res.status });
  return res;
}

export async function command(action, fields) {
  return (await api("snapshot", {
    method:"POST", headers:{"Content-Type":"application/json"},
    body: JSON.stringify({ action, ...fields }),
  })).json();
}

export async function openCloud(prefetched) {
  if (!secure) throw new Error("HTTPS required");
  let session;
  try {
    const response = (await prefetched) ?? await api("session");
    if (response.status === 401) return null;
    if (!response.ok) throw new Error("Cloud session unavailable");
    session = await response.json();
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
    visits: index.visits ?? {},
    changes: !!index.changes,
    hasReferences: !!index.hasReferences,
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

export function bindCloud(cloud, profile) {
  let host,
    busy = false,
    blocked = false,
    full = false,
    timer,
    revision;
  const status = $("status-text");
  const dot = $("status-dot");
  prune();
  const changed = () => !!host && host.dirty();
  let discarding = false;
  let retries = 0;
  const emit = label => {
    if (!host) return;
    host.save_status(label);
    window.dispatchEvent(new Event("openlark-redraw"));
  };
  function capacity({ used, limit }) {
    profile.capacity(used, limit);
    host?.project_quota(used,limit);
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
    $("usage").textContent = text;
    $("attachments").classList.toggle("almost-full", used >= limit * 0.9);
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
  $("toggle-btn").textContent = t("云空间");
  $("toggle-btn").title = cloud.name;
  const show = (str, ok) => {
    status.dataset.label = str;
    status.textContent = t(str);
    if (ok) document.getElementById("save-warning").hidden = true;
    dot.className = ok ? "status-dot connected" : "status-dot connecting";
  };

  function backup() {
    download(new Blob([host.workspace_json()], { type:"application/json" }),
      "OpenLark-recovery-" + new Date().toISOString().slice(0,10) + ".json");
  }
  async function save() {
    clearTimeout(timer);
    timer = null;
    if (!host || busy || blocked || full || leaving) return;
    if (!changed()) {
      if (host.sync_status()===t("待同步"))emit(t("已保存到云端"));
      return;
    }
    busy = true;
    show("正在保存…", false);
    emit(t("正在保存…"));
    try {
      const delta = cloud.changes && revision > 0;
      const packet = host.start_save(revision);
      const body = delta || !revision ? packet : JSON.stringify({ revision, snapshot:JSON.parse(host.workspace_json()) });
      const res = await api("snapshot", {method:delta ? "PATCH" : "PUT",
        headers:{"Content-Type":"application/json"},body});
      const result = await res.json();
      if (result.revision !== revision + 1) throw new Error("Revision");
      revision = result.revision;
      host.confirm_save();
      retries=0;
      capacity(result);
      show("已保存到云端", true);
      emit(t("已保存到云端") + " " + new Date().toTimeString().slice(0,5));
      if (changed()) timer = setTimeout(save, 300);
      else await forget(cloud.account);
    } catch (e) {
      if (e.status === 409 && retries++ < 3) {
        try {
          const latest=await readWorkspace();
          const count=latest.snapshot ? host.rebase(JSON.stringify(latest.snapshot)) : -1;
          if (count >= 0) {
            revision=latest.revision;
            capacity(latest);
            const label=changed()?"已合并，正在同步":"已保存到云端";
            show(label,true);
            emit(t(label));
            if (changed()) timer=setTimeout(save,320);
            else await forget(cloud.account);
            return;
          }
        } catch { /* Preserve the local workspace before offering recovery. */ }
      }
      full=e.status===507;
      blocked=[409,401,413].includes(e.status);
      const rescued=await protect(cloud.account,host);
      const label=({409:"版本冲突，修改仍保留",401:"登录过期，请重新登录",
        413:"工作区过大，请导出备份",507:"1 GB 空间已满，请清理附件"})[e.status]
        || (rescued ? "网络异常，已保留草稿" : "保存失败，请勿关闭页面");
      show(label,false);
      emit(t(label));
      syncWarning(label,()=>{
        if(e.status===401 && rescued) location.assign("/api/cloud/login");
        else {full=blocked=false;retries=0;save();}
      },backup);
    } finally { busy=false; }
  }
  window.addEventListener("online",save);
  const schedule = event => {
    if (!host) return;
    full = false;
    if (!busy && !blocked && host && event?.type !== "pointerup" && !timer) emit(t("待同步"));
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
    if (!discarding && (busy || changed())) {
      e.preventDefault();
      e.returnValue = true;
    }
  });
  window.addEventListener("pageshow", (e) => {
    if (e.persisted) location.reload();
  });
  $("save-btn").onclick = () => {
    full = blocked = false;
    retries=0;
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
      await exportArchive(api, host.saved_json(), rev,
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
        blocked = false;
        return;
      }
    }
    if (changed()) await protect(cloud.account,host);
    discarding=true;
    location.replace(reason === "changed" ? "/" : "/?cloud=signed-out");
  };
  let checking = false;
  const check = async () => {
    if (checking || leaving || document.hidden) return;
    checking = true;
    try {
      const session = await (await api("session")).json();
      if (session.account !== cloud.account) {
        document.getElementById("openlark-stage").hidden=true;
        if (changed()) await protect(cloud.account,host);
        discarding=true;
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
  setupFiles(api, download, refreshQuota, () => {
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
    if (name === "language") languagePicker(host, waitForChanges);
  }
  window.addEventListener("openlark-language", () => {
    $("toggle-btn").textContent = t("云空间");
    if (status.dataset.label) status.textContent = t(status.dataset.label);
  });
  return {
    action,
    search: query => command("search",{query}),
    async rescue(editor) {
      const draft = await recover(cloud.account);
      if (!draft) return;
      if (confirm(t("发现未同步草稿，恢复并与云端合并？"))) {
        if (!editor.recover(...draft)) {
          download(new Blob([draft[1]], {type:"application/json"}),"OpenLark-recovery.json");
        }
      } else if (!confirm(t("放弃这份未同步草稿？"))) {
        throw new Error("Recovery cancelled");
      }
      if (!editor.dirty()) await forget(cloud.account);
    },
    async link(editor, raw) {
      const {action,id,value,...data}=JSON.parse(raw);
      let result={};
      try {
        if(action==="copy"){
          await navigator.clipboard.writeText(value);
          result={copied:true};
        } else {
          if(action==="share"){
            while (busy) await new Promise(done=>setTimeout(done,60));
            await save();
            if (changed()||busy||blocked||leaving) throw new Error("sync pending");
            data.revision=revision;
          }
          result=await command(action,{id,...data});
        }
      } catch { /* A failed request must not display a success confirmation. */ }
      if(editor!==host||leaving)return;
      editor.finish_link(id,JSON.stringify(result));
      window.dispatchEvent(new Event("openlark-redraw"));
    },
    async sendFeedback(editor, body) {
      let code = 0;
      try {
        const res = await api("feedback", {
          method: "POST", headers: { "Content-Type": "application/json" }, body,
        });
        const response = await res.json();
        if (response.id === JSON.parse(body).id) code = 200;
      } catch (error) {
        code = error.status === 429 ? 429 : 0;
      }
      if (editor !== host || leaving) return;
      editor.finish_feedback(code);
      window.dispatchEvent(new Event("openlark-redraw"));
    },
    languageChanged(code) {
      if (currentLanguage() !== code) changeLanguage(code).catch(() => {
        host?.set_language(currentLanguage());
        window.dispatchEvent(new Event("openlark-redraw"));
      });
    },
    capacity,
    waitForChanges,
    flag(...args) {
      updating = changeFlags(...args).finally(() => {
        updating = null;
      });
      return updating;
    },
    projectCloud: {
      get account() { return !leaving && !loggingOut ? cloud.account : null; },
      get revision() { return revision; },
    },
    active: () => !leaving && !loggingOut,
    attach(editor, workspace) {
      host = editor;
      revision = workspace.revision;
      emit(t("已保存到云端"));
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
  if(index.changes)return command("flags",{ids:ids.map(Number),flag,value,revision:index.revision});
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
