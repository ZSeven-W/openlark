// Only the build-time allowlist is eligible. Never forward a page URL, API
// request, user-controlled path, or session information to the asset host.
export function createAssetLoader(manifest) {
  let retryAfter = 0;
  return async (name, { priority = "auto", timeout = 120000, progress } = {}) => {
    const entry = manifest?.files[name];
    if (entry && Date.now() >= retryAfter && globalThis.crypto?.subtle && globalThis.DecompressionStream) {
      try {
        return await fromEdge(manifest.origin, entry, name, priority, progress);
      } catch {
        // Don't make later lazy modules wait on a blocked or stale edge.
        retryAfter = Date.now() + 60000;
        progress?.(0);
      }
    }
    return fetch(new URL(name, import.meta.url), { priority, signal: AbortSignal.timeout(timeout) });
  };
}

async function fromEdge(origin, [hash, size], name, priority, progress) {
  const controller = new AbortController();
  // Bound connection and idle time separately. A healthy large transfer can
  // take longer than the startup budget without needing a second download.
  const abort = () => controller.abort();
  const deadline = setTimeout(abort, priority === "low" ? 30000 : 15000);
  let timer = setTimeout(abort, 1500);
  try {
    const res = await fetch(origin + "/assets/" + hash + ".bin", {
      mode: "cors",
      credentials: "omit",
      referrerPolicy: "no-referrer",
      redirect: "error",
      priority,
      signal: controller.signal,
    });
    if (res.status !== 200 || !res.body) throw new Error("Unavailable edge asset");
    const reader = res.body.getReader();
    const bytes = new Uint8Array(size);
    let offset = 0;
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      clearTimeout(timer);
      timer = setTimeout(abort, 3500);
      bytes.set(value, offset); // A larger body than advertised fails closed.
      offset += value.length;
      progress?.(offset / size);
    }
    if (offset !== size) throw new Error("Incomplete edge asset");
    const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
    const actual = Array.from(digest, (n) => n.toString(16).padStart(2, "0")).join("");
    if (actual !== hash) throw new Error("Edge asset integrity mismatch");
    // Only verified gzip bytes reach the streaming WASM compiler or font parser.
    const body = new Response(bytes).body.pipeThrough(new DecompressionStream("gzip"));
    const type = name.endsWith(".wasm") ? "application/wasm" : "application/octet-stream";
    return new Response(body, { headers: { "Content-Type": type } });
  } finally {
    clearTimeout(timer);
    clearTimeout(deadline);
    controller.abort();
  }
}
