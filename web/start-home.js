// Bundled into the small, hash-pinned origin entry point. An unavailable
// CDN must never block login or start two copies of the application.
const entry = document.currentScript;
document.querySelector("#home-start img").src = document.querySelector('link[rel="icon"]').href;
const { edge, local, integrity } = entry.dataset;
if (!location.hash.startsWith("#share=") && location.protocol === "https:") {
  const link = document.createElement("link");
  link.rel = "preconnect";
  link.href = location.origin.replace("://ol.", "://sso.");
  document.head.append(link);
  // This request is always same-origin. Never send the session to Pages.
  entry.session = fetch("/api/cloud/session", {
    headers: { "X-OpenLark-Client": "web" },
    credentials: "same-origin",
    cache: "no-store",
    redirect: "error",
    signal: AbortSignal.timeout(30000),
  }).catch(() => null);
}

function load(src, onerror) {
  const script = document.createElement("script");
  script.type = "module";
  script.crossOrigin = "anonymous";
  script.referrerPolicy = "no-referrer";
  script.integrity = integrity;
  script.onerror = onerror;
  script.src = src;
  document.head.append(script);
}

let requested = false;
function fallback() {
  if (requested || !entry.isConnected) return;
  requested = true;
  load(local, () => {
    if (entry.isConnected) document.getElementById("home-retry").hidden = false;
  });
}
// Prefer a warm edge cache, but let a nearby origin compete quickly.
// On a slow cross-region navigation, give the edge a longer head start.
const navigation = globalThis.performance?.getEntriesByType?.("navigation")[0];
const firstByte = navigation?.responseStart;
const nearby = firstByte > 0 && firstByte <= 250;
setTimeout(fallback, nearby ? 180 : 1200);
load(edge, fallback);
