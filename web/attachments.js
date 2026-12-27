import { icon } from "./icons.js";
import { localize, t } from "./language.js";

const el = (name) => document.getElementById("openlark-" + name);
const max = 20 * 1024 * 1024;
function sizeLabel(n) {
  if (n < 1024) return n + " B";
  if (n < 1048576) return Math.ceil(n / 1024) + " KB";
  return (n / 1048576).toFixed(1) + " MB";
}

function fileKind(name) {
  const ext = name.split(".").pop().toLowerCase();
  if (["png", "jpeg", "jpg", "webp", "gif", "avif", "heic", "svg"].includes(ext)) return "image";
  if (["csv", "xls", "xlsx", "ods"].includes(ext)) return "sheet";
  if (["zip", "gz", "7z", "rar", "tar"].includes(ext)) return "archive";
  return ext === "pdf" ? "pdf" : "doc";
}

function smallButton(symbol, label, handle) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "file-action " + symbol;
  button.title = label;
  button.setAttribute("aria-label", label);
  button.innerHTML = icon(symbol, 16);
  button.onclick = handle;
  return button;
}

export function setupFiles(api, download, refreshQuota, retrySave) {
  const dialog = el("attachments");
  const picker = el("upload");
  const drop = el("drop");
  const count = el("file-count");
  const list = el("file-list");
  const notice = el("file-notice");
  const empty = el("file-empty");
  const removeDialog = el("remove-file");
  const filter = document.createElement("input");
  filter.type = "search";
  filter.className = "attachment-filter";
  filter.hidden = true;
  dialog.querySelector(".list-heading").append(filter);
  let all = [];
  const displayFiles = () => {
    filter.hidden = !all.length;
    filter.placeholder = t("搜索附件");
    filter.setAttribute("aria-label",filter.placeholder);
    const value = filter.value.trim().toLocaleLowerCase();
    const files = all.filter(file => file.name.toLocaleLowerCase().includes(value));
    count.textContent = value ? files.length + " / " + all.length : all.length;
    empty.hidden = files.length > 0;
    empty.querySelector("span").textContent = all.length ? t("没有匹配的附件") : t("还没有附件");
    list.hidden = !files.length;
    list.replaceChildren(...files.map(row));
  };
  filter.oninput = displayFiles;
  let request = 0, busy = false, dragDepth = 0;
  localize(dialog, true);
  localize(removeDialog, true);
  dialog.querySelector(".dismiss").innerHTML = icon("close", 19);
  dialog.querySelector(".file-heading-mark").innerHTML = icon("paperclip", 18);
  dialog.querySelector(".quota-icon").innerHTML = icon("storage", 16);
  dialog.querySelector(".empty-icon").innerHTML = icon("folder", 18);
  dialog.querySelector(".retry-files").onclick = () => refresh();
  const say = (text = "", state = "") => {
    notice.dataset.state = state;
    notice.querySelector("span").textContent = text;
    notice.hidden = !text;
  };
  const failed = (e) => {
    const msg = {
      401: "请重新登录",
      413: "每个附件最多 20 MB",
      507: "空间已满，请删除不再需要的附件。",
    };
    say(t(msg[e.status] || "附件操作失败，请稍后重试"), "error");
  };
  const lock = (locked) => {
    busy = locked;
    picker.disabled = drop.disabled = locked;
    dialog.setAttribute("aria-busy", String(locked));
    for (const btn of list.querySelectorAll("button")) btn.disabled = locked;
  };
  const askRemove = (name) => new Promise((resolve) => {
    removeDialog.classList.toggle("dark-profile", dialog.classList.contains("dark-profile"));
    removeDialog.querySelector("p").textContent = name;
    removeDialog.returnValue = "";
    removeDialog.addEventListener("close", () => resolve(removeDialog.returnValue === "delete"), { once: true });
    removeDialog.showModal();
  });

  function row(file) {
    const path = "files/" + encodeURIComponent(file.id);
    const item = document.createElement("li");
    const kind = fileKind(file.name);
    const mark = document.createElement("i");
    mark.className = "file-symbol " + kind;
    mark.innerHTML = icon(kind === "pdf" ? "doc" : kind, 17);
    const details = document.createElement("div");
    details.className = "file-details";
    const name = document.createElement("bdi");
    name.textContent = file.name;
    name.title = file.name;
    const size = document.createElement("small");
    size.textContent = sizeLabel(file.size);
    details.append(name, size);
    const get = async () => {
      if (busy) return;
      lock(true);
      say(t("正在下载…"));
      try {
        download(await (await api(path)).blob(), file.name);
        say();
      } catch (e) { failed(e); } finally { lock(false); }
    };
    const remove = async () => {
      if (busy || !await askRemove(file.name)) return;
      lock(true);
      try {
        await api(path, { method: "DELETE" });
        await refresh(t("附件已删除"));
        retrySave();
      } catch (e) { failed(e); } finally { lock(false); }
    };
    item.append(mark, details,
      smallButton("download", t("下载") + " " + file.name, get),
      smallButton("trash", t("删除") + " " + file.name, remove));
    return item;
  }

  async function refresh(message = "") {
    const id = ++request;
    if (!busy) say(t("正在读取附件…"));
    try {
      const [files] = await Promise.all([api("files").then((r) => r.json()), refreshQuota()]);
      if (id !== request) return;
      all = files;
      displayFiles();
      say(message, "success");
    } catch (e) {
      if (id === request) failed(e);
    }
  }
  async function upload(files) {
    if (busy || !files.length) return;
    if (files.some((f) => f.size > max || f.size === 0)) {
      say(t(files.some((f) => f.size > max) ? "每个附件最多 20 MB" : "不能上传空文件"), "error");
      return;
    }
    ++request;
    filter.value="";
    lock(true);
    let sent = 0;
    try {
      for (const file of files) {
        say(t("正在上传…") + " " + (sent + 1) + " / " + files.length);
        await api("files", {
          method: "POST",
          headers: {
            "X-OpenLark-Name": encodeURIComponent(file.name),
            "Content-Type": "application/octet-stream",
          },
          body: file,
        });
        sent++;
      }
      await refresh(t("文件已上传") + " · " + sent);
    } catch (e) {
      if (sent) await refresh();
      failed(e);
    } finally {
      lock(false);
    }
  }

  el("files-btn").onclick = () => {
    dialog.classList.toggle("dark-profile", Boolean(window.__openlarkHost?.dark_mode()));
    if (!dialog.open) { filter.value="";dialog.showModal(); }
    if (!busy) refresh();
  };
  drop.onclick = () => picker.click();
  picker.onchange = () => {
    const files = Array.from(picker.files);
    picker.value = "";
    upload(files);
  };
  function resetDrag() {
    dragDepth = 0;
    drop.classList.remove("dragging");
  }
  dialog.onclose = resetDrag;
  dialog.addEventListener("click", (e) => {
    const r = dialog.getBoundingClientRect();
    if (e.target === dialog && (e.clientX < r.left || e.clientX > r.right ||
      e.clientY < r.top || e.clientY > r.bottom)) dialog.close();
  });
  dialog.ondragenter = (event) => {
    event.preventDefault();
    if (!busy && ++dragDepth === 1) drop.classList.add("dragging");
  };
  dialog.ondragover = (e) => { e.preventDefault(); e.dataTransfer.dropEffect = busy ? "none" : "copy"; };
  dialog.ondragleave = () => { if (--dragDepth <= 0) resetDrag(); };
  dialog.ondrop = (e) => {
    e.preventDefault();
    resetDrag();
    upload(Array.from(e.dataTransfer.files));
  };
}
