// Public assets only. Never prefetch a document, snapshot or SSO response.
export function scheduleWarmup({ home, active, load, page = document, network = navigator.connection }) {
  if (network?.saveData) return;
  let cancelled = false;
  const stop = () => {
    cancelled = true;
    page.removeEventListener("visibilitychange", start);
  };
  const start = () => {
    if (cancelled || page.hidden || !active()) return;
    page.removeEventListener("visibilitychange", start);
    // Yield until the authenticated home has actually painted.
    requestAnimationFrame(() => setTimeout(async () => {
      if (cancelled || !active()) return;
      if (page.hidden) {
        page.addEventListener("visibilitychange", start);
        return;
      }
      try {
        const editor = await load();
        if (active() && !cancelled) await editor.warmup(active);
      } catch {
        // A foreground navigation retries any failed import / module.
      }
    }, 0));
  };
  home.addEventListener("exit-home", stop, { once: true });
  if (page.hidden) page.addEventListener("visibilitychange", start);
  else start();
}

// Keep the first batch small. Once the runtime is ready, link the remaining
// views two at a time so a background download cannot monopolize the origin.
export async function warmRoutes(routes, runtime, ensure, active) {
  const queue = [...new Set([routes.org, routes.drive, routes.home, ...Object.values(routes)].filter(Boolean))];
  const first = queue.splice(0, 2);
  const ready = runtime();
  const started = Promise.allSettled(first.map(ensure));
  await ready;
  await started;
  async function next() {
    while (queue.length && active()) {
      try {
        await ensure(queue.shift());
      } catch {
        // One unavailable view must not prevent other views being prepared.
      }
    }
  }
  await Promise.all([next(), next()]);
}
