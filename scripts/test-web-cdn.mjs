import assert from "node:assert/strict";
import { createHash } from "node:crypto";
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
