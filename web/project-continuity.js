// Workspace archives are user-selected files. Read bounded slices, never
// unpack archive names on disk or pass a URL from the pack to fetch().
import { exportArchive } from "./migration.js";

const MiB = 1 << 20;
const validId = (s) => typeof s === "string" && /^[0-9a-f]{8}-([0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(s);
const requireOk = (condition) => {
  if (!condition) throw new Error("Invalid or changed OpenLark archive");
};
const decoder = new TextDecoder("utf-8", { fatal: true });
const digest = async (bytes) => [...new Uint8Array(await crypto.subtle.digest("SHA-256", bytes))]
  .map((x) => x.toString(16).padStart(2, "0")).join("");
const field = (header, offset, length) =>
  decoder.decode(header.subarray(offset, offset + length)).replace(/\0+$/, "").trimEnd();
const octal = (str) => {
  const digits = str.trim();
  requireOk(/^[0-7]+$/.test(digits));
  return parseInt(digits, 8);
};

export async function inspectArchive(file) {
  requireOk(file.size >= 2048 && file.size <= 1280 * MiB && file.size % 512 === 0);
  let pos = 0, total = 0, workspace, snapshot, fingerprint, files;
  const slices = [], measured = [];
  while (pos + 512 <= file.size) {
    const h = new Uint8Array(await file.slice(pos, pos + 512).arrayBuffer());
    pos += 512;
    if (h.every((v) => v === 0)) {
      requireOk(files && file.size - pos >= 512 && file.size - pos <= MiB);
      requireOk(new Uint8Array(await file.slice(pos).arrayBuffer()).every((v) => v === 0));
      return { snapshot, fingerprint, files, slices };
    }
    requireOk(!files && (h[156] === 48 || h[156] === 0));
    requireOk(field(h, 345, 155) === "" && field(h, 157, 100) === "");
    const checksum = octal(field(h, 148, 8).replace(/\0/g, ""));
    h.fill(32, 148, 156);
    requireOk(h.reduce((sum, v) => sum + v, 0) === checksum);
    const path = field(h, 0, 100), size = octal(field(h, 124, 12));
    requireOk(size > 0 && pos + size <= file.size);
    const payload = file.slice(pos, pos + size);
    pos += Math.ceil(size / 512) * 512;
    if (!snapshot) {
      requireOk(path === "workspace.json" && size <= 64 * MiB);
      const bytes = await payload.arrayBuffer();
      workspace = await digest(bytes);
      snapshot = JSON.parse(decoder.decode(bytes));
      requireOk(snapshot?.user?.id === 1 && Array.isArray(snapshot.docs));
      total = size;
    } else if (path === "manifest.json") {
      requireOk(size <= 96 * MiB);
      const bytes = await payload.arrayBuffer();
      const m = JSON.parse(decoder.decode(bytes));
      requireOk(m.format === "openlark-cloud-1" && workspace === m.workspace);
      requireOk(Array.isArray(m.files) && m.files.length === slices.length);
      for (const [i, item] of m.files.entries()) {
        const name = item.name;
        requireOk(typeof name === "string" && !!name.trim() && name.trim() === name);
        requireOk(!/[/\\\x00-\x1f\x7f]/.test(name) && name !== "." && name !== "..");
        requireOk(new TextEncoder().encode(name).length <= 768);
        requireOk(item.size === slices[i].size && item.sha256 === measured[i]);
      }
      files = m.files;
      fingerprint = await digest(bytes);
    } else {
      requireOk(path === "files/" + slices.length && slices.length < 100000 && size <= 20 * MiB);
      total += size;
      requireOk(total <= 1024 * MiB);
      slices.push(payload);
      measured.push(await digest(await payload.arrayBuffer()));
    }
  }
  throw new Error("Archive was truncated");
}

function select() {
  return new Promise((resolve, reject) => {
    const picker = document.createElement("input");
    picker.type = "file";
    picker.accept = ".tar,application/x-tar";
    picker.onchange = () => picker.files[0] ? resolve(picker.files[0]) : reject(new Error("Cancelled"));
    picker.oncancel = () => reject(new Error("Cancelled"));
    picker.click();
  });
}
function save(blob, name) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url; a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

let current;
export async function handle(op, data, cloud, getSnapshot) {
  const account = cloud?.account;
  if (!account || location.protocol !== "https:") throw new Error("Sign in to your destination first.");
  if (current?.account !== account) current = null;
  if (op === "close") { current = null; return null; }
  const api = async (path, init = {}) => {
    if (cloud.account !== account) throw new Error("Account changed");
    const res = await fetch("/api/cloud/" + path, {
      ...init,
      headers: { ...init.headers, "X-OpenLark-Client": "web", "X-OpenLark-Account": account },
      credentials: "same-origin", redirect: "error", cache: "no-store",
      signal: AbortSignal.timeout(120000),
    });
    if (!res.ok || cloud.account !== account) throw new Error("Cloud transfer failed (" + res.status + ")");
    return res;
  };
  const directory = async () => (await api("snapshot?view=home")).json();
  const list = async () => (await api("files")).json();
  if (op === "archive") {
    const start = cloud.revision;
    const snapshot = getSnapshot ? await getSnapshot() : (await (await api("snapshot")).json()).snapshot;
    if (!snapshot) throw new Error("No saved workspace");
    await exportArchive(api, typeof snapshot === "string" ? snapshot : JSON.stringify(snapshot),
      start, () => account === cloud.account && cloud.revision === start, save, () => {});
    return null;
  }
  if (op === "open") {
    const archive = await inspectArchive(await select());
    const { used, limit, revision } = await directory();
    if (account !== cloud.account || revision !== cloud.revision) throw new Error("Workspace changed. Reload before restoring.");
    current = { account, ...archive, revision };
    return { snapshot: archive.snapshot, files: archive.files, fingerprint: archive.fingerprint,
      used, limit, revision };
  }
  const saved = current;
  if (!saved) throw new Error("Reopen the archive");
  if (op === "extract") {
    const f = saved.files[data.index];
    requireOk(f && await digest(await saved.slices[data.index].arrayBuffer()) === f.sha256);
    save(saved.slices[data.index], f.name);
    return null;
  }
  requireOk(saved.fingerprint === data.fingerprint);
  const matches = async (f, entry) => {
    if (!f || !entry || !validId(f.id) || f.name !== entry.name || f.size !== entry.size) return false;
    const bytes = await (await api("files/" + f.id)).arrayBuffer();
    return bytes.byteLength === entry.size && await digest(bytes) === entry.sha256;
  };
  const receipts = Object.entries(data.receipts || {});
  const usedIds = new Set(receipts.map(([, id]) => id));
  requireOk(usedIds.size === receipts.length);
  if (op !== "verify") {
    if (saved.revision !== data.revision || cloud.revision !== saved.revision ||
      (await directory()).revision !== saved.revision) throw new Error("Cloud revision changed. Preview again.");
  }
  const remote = await list();
  if (op === "transfer") {
    const index = data.index;
    const f = saved.files[index];
    requireOk(f && Number.isSafeInteger(index));
    if (data.empty && !receipts.length) {
      for (const other of remote) {
        let found = false;
        for (const expected of saved.files) {
          if (await matches(other, expected)) { found = true; break; }
        }
        if (!found) throw new Error("The target contains unrelated attachments");
      }
    }
    for (const item of remote) {
      if (!usedIds.has(item.id) && await matches(item, f)) return { index, id: item.id };
    }
    const file = saved.slices[index];
    requireOk(await digest(await file.arrayBuffer()) === f.sha256);
    const uploaded = await (await api("files", {
      method: "POST", body: file,
      headers: { "Content-Type": "application/octet-stream", "X-OpenLark-Name": encodeURIComponent(f.name) },
    })).json();
    if (!await matches(uploaded, f)) throw new Error("Failed to verify uploaded file");
    return { index, id: uploaded.id };
  }
  if (!["validate", "verify"].includes(op)) throw new Error("Unsupported recovery action");
  if (data.empty && remote.length !== receipts.length) throw new Error("Target attachments changed");
  for (const [index, id] of receipts) {
    if (!await matches(remote.find((item) => item.id === id), saved.files[index])) {
      throw new Error("Missing or changed attachment");
    }
  }
  if (op === "verify") return (await (await api("snapshot")).json()).snapshot;
  if ((await directory()).revision !== saved.revision) throw new Error("Target changed. Preview again.");
  return { fingerprint: saved.fingerprint };
}
