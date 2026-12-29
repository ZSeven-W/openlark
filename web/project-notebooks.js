// The source picker reads relative paths only. No server endpoint is contacted
// until the user reviews the destination and confirms the individual request.
import { handle as files } from "./project-formats.js";

function destination(input) {
  const u = new URL(input);
  if (u.protocol !== "https:" || u.username || u.password || u.hash)
    throw new Error("Use a credential-free HTTPS address");
  return u;
}

async function read(response) {
  if (!response.ok || !response.body) throw new Error("Source unavailable (" + response.status + ")");
  const reader = response.body.getReader();
  const chunks = [];
  let n = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    n += value.length;
    if (n > 2 * 1024 * 1024) {
      await reader.cancel();
      throw new Error("The response exceeds 2 MiB");
    }
    chunks.push(value);
  }
  return new Blob(chunks);
}

function encode(bytes) {
  let raw = "";
  for (let i = 0; i < bytes.length; i += 0x4000)
    raw += String.fromCharCode(...bytes.subarray(i, i + 0x4000));
  return btoa(raw);
}

export async function handle(op, data) {
  if (op === "files" || op === "folder") {
    const batch = await files(op);
    if (op === "folder") batch.files = batch.files.filter(f => /\.(md|markdown)$/i.test(f.path));
    return batch;
  }
  if (op === "save") {
    const filename = data.path.split("/").pop();
    if (!filename || /[\\:\0]/.test(filename)) throw Error("Invalid file name");
    const url = URL.createObjectURL(new Blob([Uint8Array.from(atob(data.data), c => c.charCodeAt(0))]));
    const link = document.createElement("a");
    link.href = url;
    link.download = filename;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 30000);
    return null;
  }
  if (op !== "capture" && op !== "recognize") throw Error("Unknown action");
  const url = destination(data.url);
  const init = {
    credentials: "omit", referrerPolicy: "no-referrer", redirect: "error",
    cache: "no-store", mode: "cors", signal: AbortSignal.timeout(90000),
  };
  try {
    if (op === "capture") {
      const response = await fetch(url, init);
      if (!/^(text\/(html|plain)|application\/xhtml\+xml)\b/i.test(response.headers.get("Content-Type") || ""))
        throw Error("Expected an HTML page");
      const body = await read(response);
      return { files: [{ path: data.name, data: encode(new Uint8Array(await body.arrayBuffer())) }], errors: [] };
    }
    const headers = { "Content-Type": "application/json" };
    if (data.key) headers.Authorization = "Bearer " + data.key;
    const response = await fetch(url, { ...init, method: "POST", headers, body: JSON.stringify(data.request) });
    const parsed = JSON.parse(await (await read(response)).text());
    return { text: parsed.text, pages: parsed.pages, segments: parsed.segments };
  } catch {
    throw Error("Request failed. Check the source URL, size, authorization and CORS.");
  }
}
