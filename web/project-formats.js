// User-selected files stay in memory until the user commits a reviewed batch.
// Neither picker nor drop handler has access to the cloud account or snapshot.
const MiB = 1024 * 1024;
const isHidden = path => path.split("/").some(p => p.startsWith(".") || p === "__MACOSX");
const zh = () => document.documentElement.lang.startsWith("zh");
const label = (cn, en) => zh() ? cn : en;

function openPicker(directory) {
  return new Promise((resolve, reject) => {
    const picker = document.createElement("input");
    picker.type = "file";
    picker.multiple = true;
    if (directory) picker.webkitdirectory = true;
    picker.hidden = true;
    document.body.append(picker);
    const finish = files => {
      picker.remove();
      resolve([...files].map(file => ({file, path: file.webkitRelativePath || file.name})));
    };
    picker.onchange = () => finish(picker.files);
    picker.oncancel = () => finish([]);
    try {
      if (picker.showPicker) picker.showPicker();
      else picker.click();
    } catch (e) {
      picker.remove();
      reject(e);
    }
  });
}

function encode(bytes) {
  let raw = "";
  for (let i = 0; i < bytes.length; i += 0x4000) {
    raw += String.fromCharCode(...bytes.subarray(i, i + 0x4000));
  }
  return btoa(raw);
}

async function selected(items) {
  const files = [], errors = [];
  let size = 0;
  for (const {file, path} of items) {
    if (!file || isHidden(path)) continue;
    if (files.length + errors.length >= 4096) throw Error(label("每次最多选择 4096 个文件", "Select up to 4,096 files"));
    if (file.size > (/\.zip$/i.test(path) ? 64 : 20) * MiB) {
      errors.push(path + label(" · 超过文件大小限制", " · file too large"));
      continue;
    }
    if ((size += file.size) > 64 * MiB) throw Error(label("请分批选择，每批不超过 64 MiB", "Split this batch into groups of 64 MiB"));
    try {
      files.push({path, data: encode(new Uint8Array(await file.arrayBuffer()))});
    } catch {
      errors.push(path + label(" · 读取失败", " · read failed"));
    }
  }
  return {files, errors};
}

async function fromEntries(entries) {
  const items = [];
  async function visit(entry, parent, depth) {
    if (!entry || isHidden(entry.name)) return;
    if (depth > 96 || items.length >= 4096) throw Error(label("目录层级或文件数超过限制", "Directory depth or file count exceeded"));
    const path = parent + entry.name;
    if (entry.isFile) {
      const file = await new Promise((resolve,reject) => entry.file(resolve,reject));
      items.push({file, path});
    } else if (entry.isDirectory) {
      const reader = entry.createReader();
      for (;;) {
        const page = await new Promise((resolve,reject) => reader.readEntries(resolve,reject));
        if (!page.length) break;
        for (const child of page) await visit(child, path + "/", depth + 1);
      }
    }
  }
  for (const entry of entries) await visit(entry, "", 0);
  return selected(items);
}

// Capture entries during the drop event, before the browser clears DataTransfer.
export function installDrop(receive) {
  const over = e => {
    if (e.dataTransfer?.types.includes("Files")) e.preventDefault();
  };
  const drop = async e => {
    if (!e.isTrusted || !e.dataTransfer?.types.includes("Files")) return;
    e.preventDefault();
    try {
      const entries = [...e.dataTransfer.items].map(i => i.webkitGetAsEntry?.()).filter(Boolean);
      const items = [...e.dataTransfer.files].map(file => ({file,path:file.name}));
      const result = entries.length ? await fromEntries(entries) : await selected(items);
      receive(result);
    } catch (error) {
      receive({files:[],errors:[error.message || label("无法打开目录","Cannot read folder")]});
    }
  };
  window.addEventListener("dragover", over);
  window.addEventListener("drop", drop);
  return () => {
    window.removeEventListener("dragover", over);
    window.removeEventListener("drop", drop);
  };
}

export async function handle(op, data) {
  if (op === "files" || op === "folder") return selected(await openPicker(op === "folder"));
  if (op !== "save") throw new Error("Unknown file action");
  const raw = atob(data.data);
  const bytes = new Uint8Array(raw.length);
  for (let i=0; i<raw.length; i++) bytes[i]=raw.charCodeAt(i);
  const url = URL.createObjectURL(new Blob([bytes], { type: "application/zip" }));
  try {
    const link = document.createElement("a");
    link.href = url;
    link.download = "OpenLark-export.zip";
    document.body.append(link);
    link.click();
    link.remove();
  } finally {
    setTimeout(() => URL.revokeObjectURL(url), 30000);
  }
  return {saved:true};
}
