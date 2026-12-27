import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import test from "node:test";
import { gzipSync } from "node:zlib";
import { createAssetLoader } from "../web/static-assets.js";

const wasm = Uint8Array.of(0, 97, 115, 109, 1, 0, 0, 0);
const packed = gzipSync(wasm);
const hash = createHash("sha256").update(packed).digest("hex");
const name = "pkg/core.wasm";
const origin = "https://static.example.test";
const manifest = { origin, files: { [name]: [hash, packed.length] } };

test("only verified public bytes are compiled, with no credentials or referrer", async (t) => {
  const request = t.mock.method(globalThis, "fetch", async () => new Response(packed));
  const progress = [];
  const response = await createAssetLoader(manifest)(name, { progress: (n) => progress.push(n) });
  assert.equal(request.mock.callCount(), 1);
  const [url, opts] = request.mock.calls[0].arguments;
  assert.equal(url, origin + "/assets/" + hash + ".bin");
  assert.equal(opts.credentials, "omit");
  assert.equal(opts.referrerPolicy, "no-referrer");
  assert.equal(opts.redirect, "error");
  assert.equal(opts.mode, "cors");
  assert.equal(progress.at(-1), 1);
  await WebAssembly.compileStreaming(response);
});

test("self-hosted builds and unlisted resources stay on the origin", async (t) => {
  const request = t.mock.method(globalThis, "fetch", async () => new Response("origin"));
  await createAssetLoader(null)(name);
  await createAssetLoader(manifest)("fonts/other.ttf");
  assert.equal(request.mock.callCount(), 2);
  for (const call of request.mock.calls) assert.equal(call.arguments[0].protocol, "file:");
});

for (const [scenario, edge] of Object.entries({
  blocked: () => { throw new TypeError("offline"); },
  unavailable: () => new Response(null, { status: 503 }),
  truncated: () => new Response(packed.subarray(1)),
  oversized: () => new Response(Buffer.concat([packed, packed])),
  corrupt: () => new Response(Buffer.alloc(packed.length)),
})) {
  test(scenario + " edge falls back and skips subsequent edge retries", async (t) => {
    const request = t.mock.method(globalThis, "fetch", async (url) =>
      String(url).startsWith(origin) ? edge() : new Response("origin"),
    );
    const load = createAssetLoader(manifest);
    for (let attempt = 0; attempt < 2; attempt++) {
      assert.equal(await (await load(name)).text(), "origin");
    }
    assert.equal(request.mock.callCount(), 3);
    assert.equal(request.mock.calls[0].arguments[0], origin + "/assets/" + hash + ".bin");
    assert.ok(request.mock.calls.slice(1).every((call) => call.arguments[0].pathname.endsWith("/" + name)));
  });
}

function simulateHome(hash = "", responseStart = 0) {
  const scripts = [], links = [], calls = [], timers = [];
  const entry = {
    isConnected: true,
    dataset: {
      local: "./assets/fake/app.js",
      edge: origin + "/home/app.js",
      integrity: "sha256-example",
    },
  };
  const document = {
    currentScript: entry,
    querySelector: () => ({ href: "data:image/svg+xml,mark" }),
    createElement: (tag) => ({ tag }),
    head: { append: (node) => (node.tag === "script" ? scripts : links).push(node) },
  };
  runInNewContext(readFileSync(new URL("../web/start-home.js", import.meta.url), "utf8"), {
    performance: { getEntriesByType: () => [{ responseStart }] },
    document, location: new URL("https://ol.example.test/" + hash), AbortSignal,
    setTimeout: (callback, delay) => timers.push({ callback, delay }),
    fetch: async (path, options) => { calls.push({ path, options }); return new Response("{}"); },
  });
  return { scripts, links, calls, timers, entry };
}

test("home pins both scripts and makes one parallel session request on the origin", () => {
  const { scripts, calls, timers, entry } = simulateHome();
  assert.equal(calls.length, 1);
  assert.equal(calls[0].path, "/api/cloud/session");
  assert.equal(calls[0].options.credentials, "same-origin");
  assert.equal(calls[0].options.cache, "no-store");
  assert.equal(calls[0].options.redirect, "error");
  assert.equal(scripts[0].src, entry.dataset.edge);
  scripts[0].onerror();
  timers[0].callback();
  assert.equal(scripts.length, 2);
  assert.equal(scripts[1].src, entry.dataset.local);
  for (const s of scripts) {
    assert.equal(s.integrity, entry.dataset.integrity);
    assert.equal(s.crossOrigin, "anonymous");
    assert.equal(s.referrerPolicy, "no-referrer");
  }
});

test("public links do not begin account checks or pass their token to the CDN", () => {
  const { scripts, calls, links, entry, timers } = simulateHome("#share=private-fragment");
  assert.equal(calls.length, 0);
  assert.equal(links.length, 0);
  assert.equal(scripts[0].src, entry.dataset.edge);
  entry.isConnected = false;
  timers[0].callback();
  assert.equal(scripts.length, 1);
});

test("stalled home requests start one local fallback within 1.2 seconds", () => {
  const { scripts, timers, entry } = simulateHome();
  assert.ok(timers[0].delay <= 1200);
  timers[0].callback();
  scripts[0].onerror();
  assert.deepEqual(scripts.map((s) => s.src), [entry.dataset.edge, entry.dataset.local]);
});

test("a nearby origin gets to compete before a slow edge delays the home page", () => {
  assert.equal(simulateHome("", 55).timers[0].delay, 180);
  assert.equal(simulateHome("", 820).timers[0].delay, 1200);
});
