import shell from "./pkg/home.js";

const entry = document.getElementById("home-entry");
// Even when the page module comes from Pages, dynamic imports and fallback
// URLs always resolve against this release on the application's own origin.
const local = new URL(entry?.dataset.local || import.meta.url, location.href);
export const editorURL = new URL("./editor.js", local).href;
export const markURL = document.querySelector('link[rel="icon"]').href;

export function mountShell() {
  if (!shell) return true;
  // The first copy to arrive removes the entry element. A late copy of
  // the same module from the other origin must not mount or log in again.
  if (!entry?.isConnected) return false;
  const style = document.createElement("style");
  style.textContent = shell.css;
  document.head.append(style);
  const template = document.createElement("template");
  template.innerHTML = shell.body;
  template.content.querySelector("#openlark-boot img").src = markURL;
  document.body.replaceChildren(template.content);
  return true;
}

export function takeSession() {
  const session = entry?.session;
  if (entry) delete entry.session;
  return session;
}

export async function loadStrings(code) {
  const opts = { credentials: "omit", redirect: "error", referrerPolicy: "no-referrer" };
  const item = shell?.languages[code];
  // When the origin copy won, don't pay a second CDN timeout for translations.
  if (item && new URL(import.meta.url).origin !== local.origin) {
    try {
      const res = await fetch(item.url, {
        ...opts, integrity: item.integrity, signal: AbortSignal.timeout(1500),
      });
      if (res.ok) return await res.json();
    } catch {
      // Blocked Pages, stale assets, or a digest mismatch: use this build's copy.
    }
  }
  const res = await fetch(new URL("./ui-" + code + ".json", local), {
    ...opts, signal: AbortSignal.timeout(10000),
  });
  if (!res.ok) throw new Error("Language pack unavailable");
  return res.json();
}
