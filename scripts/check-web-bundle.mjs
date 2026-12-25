// Validate the generated binary interface without running any browser APIs.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { gunzipSync } from "node:zlib";
const root = process.argv[2] || "target/openlark-web";
const version = readFileSync(join(root, "bundle-id"), "utf8").trim();
assert.match(version, /^[a-f0-9]{16}$/);
const assets = join(root, "assets", version);
const shell = readFileSync(join(root, "index.html"), "utf8");
assert.ok(shell.includes("assets/" + version + "/app.js"));
assert.doesNotMatch(shell, /\.wasm|\.otf|editor\.js/);
const files = readdirSync(join(assets, "pkg")).filter((f) => f.endsWith(".wasm"));
assert.equal(files.length, 8);
function compile(name) {
  const path = join(assets, "pkg", name);
  const bytes = readFileSync(path);
  assert.ok(bytes.equals(gunzipSync(readFileSync(path + ".gz"))));
  return new WebAssembly.Module(bytes);
}
const core = compile("core.wasm");
const imports = Object.create(null);
for (const imp of WebAssembly.Module.imports(core)) {
  assert.equal(imp.kind, "function");
  (imports[imp.module] ??= Object.create(null))[imp.name] = () => {
    throw Error("Unexpected browser call");
  };
}
const primary = new WebAssembly.Instance(core, imports).exports;
const tables = Object.values(primary).filter((v) => v instanceof WebAssembly.Table);
for (const name of files.filter((f) => f !== "core.wasm")) {
  const m = compile(name);
  assert.ok(WebAssembly.Module.imports(m).every((i) => i.module === "primary"));
  const before = tables.map((t) => Array.from({ length: t.length }, (_, i) => t.get(i)));
  new WebAssembly.Instance(m, { primary });
  let installed = 0;
  tables.forEach((table, id) =>
    before[id].forEach((v, i) => {
      if (table.get(i) === v) return;
      assert.equal(v, null, "Feature overwrote an existing table entry");
      assert.equal(typeof table.get(i), "function");
      installed++;
    }),
  );
  assert.ok(installed > 0, "Missing render entry points in " + name);
}
console.log("Verified the home entry point and all eight linked WebAssembly modules.");
