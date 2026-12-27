// A temporary rescue copy for the original signed-in account and tab. The
// session-only key never goes into the workspace or the migration archive.
const prefix = "ol.rescue.v1.";
const enc = new TextEncoder();
const slot = account => prefix + account;
export async function protect(account, editor) {
  try {
    const cache = await caches.open("openlark-rescue-v1");
    const id = slot(account);
    const prev = JSON.parse(sessionStorage.getItem(id));
    const key = crypto.getRandomValues(new Uint8Array(32));
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const file = new URL("/.draft/" + crypto.randomUUID(), location.origin).href;
    const data = JSON.stringify([editor.saved_json(), editor.workspace_json()]);
    const cipher = await crypto.subtle.encrypt(
      { name:"AES-GCM", iv, additionalData:enc.encode(account) },
      await crypto.subtle.importKey("raw", key, "AES-GCM", false, ["encrypt"]),enc.encode(data));
    await cache.put(file, new Response(cipher, {headers:{"x-time":String(Date.now())}}));
    sessionStorage.setItem(id, JSON.stringify({key:[...key],iv:[...iv],file}));
    if (prev?.file) await cache.delete(prev.file);
    return true;
  } catch { return false; }
}
export async function forget(account) {
  try {
    const meta=JSON.parse(sessionStorage.getItem(slot(account)));
    if (meta?.file) {
      sessionStorage.removeItem(slot(account));
      await (await caches.open("openlark-rescue-v1")).delete(meta.file);
    }
  } catch { /* unavailable browser storage */ }
}
export async function recover(account) {
  try {
    const meta=JSON.parse(sessionStorage.getItem(slot(account)));
    if (!meta) return;
    const cache=await caches.open("openlark-rescue-v1");
    const response=await cache.match(meta.file);
    if (!response) return;
    const raw=await crypto.subtle.decrypt(
      {name:"AES-GCM",iv:new Uint8Array(meta.iv),additionalData:enc.encode(account)},
      await crypto.subtle.importKey("raw",new Uint8Array(meta.key),"AES-GCM",false,["decrypt"]),
      await response.arrayBuffer());
    return JSON.parse(new TextDecoder().decode(raw));
  } catch { return null; }
}
export async function prune() {
  try {
    if (!(await caches.has("openlark-rescue-v1"))) return;
    const cache=await caches.open("openlark-rescue-v1");
    for (const file of await cache.keys()) {
      const saved=Number((await cache.match(file))?.headers.get("x-time"));
      if (saved && Date.now()-saved>7*86400000) await cache.delete(file);
    }
  } catch { /* optional browser cache */ }
}
