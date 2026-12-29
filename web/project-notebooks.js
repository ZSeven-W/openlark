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

// Playback is a Blob-only operation. No path, URL, markup or request headers
// are taken from the imported document.
function playExcerpt({ start, end, data, ext, close }) {
  const types = new Map([
    ["mp3", "audio/mpeg"], ["wav", "audio/wav"], ["m4a", "audio/mp4"],
    ["ogg", "audio/ogg"], ["opus", "audio/ogg"], ["webm", "video/webm"],
    ["mov", "video/quicktime"], ["mp4", "video/mp4"],
  ]);
  const type = types.get(ext);
  if (!type || !Number.isSafeInteger(start) || !Number.isSafeInteger(end) ||
      start < 0 || start >= end || end - start > 60000 || end > 3600000000 ||
      typeof data !== "string" || !data.length || data.length > 27962028) {
    throw Error("Invalid media excerpt");
  }
  const bytes = Uint8Array.from(atob(data), c => c.charCodeAt(0));
  // Reject playlists or mislabelled HTML even if a browser tries to sniff
  // the imported payload independently of its MIME type.
  const tag = offset => String.fromCharCode(...bytes.subarray(offset, offset + 4));
  const signature = {
    mp3: tag(0).startsWith("ID3") || (bytes[0] === 255 && (bytes[1] & 224) === 224),
    wav: tag(0) === "RIFF" && tag(8) === "WAVE",
    m4a: tag(4) === "ftyp", mp4: tag(4) === "ftyp",
    mov: ["ftyp", "moov", "mdat", "wide"].includes(tag(4)),
    ogg: tag(0) === "OggS", opus: tag(0) === "OggS",
    webm: [26, 69, 223, 163].every((n, i) => bytes[i] === n),
  };
  if (!signature[ext] || bytes.length > 20 * 1024 * 1024) throw Error("Unsupported media container");
  const media = document.createElement(type.startsWith("audio/") ? "audio" : "video");
  const dialog = document.createElement("dialog");
  const exit = document.createElement("button");
  const url = URL.createObjectURL(new Blob([bytes], { type }));
  dialog.style.cssText = "border:none;border-radius:16px;padding:16px;max-width:88vw;color-scheme:light dark";
  media.style.cssText = "display:block;width:min(640px,80vw);max-height:65vh;margin-bottom:12px";
  media.controls = true;
  media.playsInline = true;
  media.disableRemotePlayback = true;
  media.setAttribute("x-webkit-airplay", "deny");
  exit.textContent = close || "Close";
  exit.onclick = () => dialog.close();
  dialog.append(media, exit);
  document.body.append(dialog);
  return new Promise((resolve, reject) => {
    const clean = () => {
      window.removeEventListener("pagehide", clean);
      media.onerror = media.onloadedmetadata = media.ontimeupdate = null;
      media.pause();
      media.removeAttribute("src");
      media.load();
      URL.revokeObjectURL(url);
      dialog.remove();
      resolve(null);
    };
    const failed = () => {
      reject(Error("Cannot play this local excerpt"));
      clean();
    };
    dialog.onclose = clean;
    window.addEventListener("pagehide", clean, { once: true });
    media.onerror = failed;
    media.onloadedmetadata = () => {
      if (!Number.isFinite(media.duration) || media.duration <= start / 1000) return failed();
      media.currentTime = start / 1000;
      media.play().catch(() => { /* Native controls allow manual playback. */ });
    };
    media.ontimeupdate = () => {
      if (media.currentTime >= end / 1000 && !media.paused) media.pause();
    };
    try {
      dialog.showModal();
      media.src = url;
    } catch {
      failed();
    }
  });
}

export async function handle(op, data) {
  if (op === "play") return playExcerpt(data);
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
