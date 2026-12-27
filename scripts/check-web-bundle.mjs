// Validate the generated binary interface without running any browser APIs.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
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
// Simplified Chinese uses inline strings. Other languages keep a local fallback.
const locales = ["zh-TW", "en-US", "ja", "ko", "fr", "es", "de", "pt", "it", "nl", "pl", "ru", "hi", "tr", "th", "vi", "id"];
const keys = Object.keys(JSON.parse(readFileSync(join(assets, "ui-en-US.json"), "utf8"))).sort();
for (const locale of locales) {
  const path = join(assets, "ui-" + locale + ".json");
  const bytes = readFileSync(path);
  assert.ok(bytes.equals(gunzipSync(readFileSync(path + ".gz"))));
  const translations = JSON.parse(bytes);
  assert.deepEqual(Object.keys(translations).sort(), keys, locale);
  assert.ok(Object.values(translations).every((value) => typeof value === "string" && value.trim()), locale);
}
const edge = shell.includes('id="home-entry"');
const ui = edge ? readFileSync(join(assets, "app.js"), "utf8") : shell;
assert.ok(ui.includes("language-dialog") && ui.includes("openlark-upload"));
if (edge) {
  const hash = createHash("sha256").update(ui).digest();
  assert.ok(shell.includes('data-integrity="sha256-' + hash.toString("base64") + '"'));
  assert.ok(shell.includes('/home/' + hash.toString("hex") + '.js"'));
  assert.match(shell, /name="referrer" content="no-referrer"/);
} else {
  assert.match(shell, /id="language-dialog"/);
  assert.match(shell, /id="openlark-upload" type="file" multiple hidden/);
}
for (const name of ["noto-color-emoji-ui.ttf", "noto-color-emoji.ttf"]) {
  const file=join(assets,"fonts",name);
  const data=readFileSync(file);
  assert(data.equals(gunzipSync(readFileSync(file+".gz"))));
  assert(data.includes("CBDT") && data.includes("CBLC") && data.includes("GSUB"));
  if(name.includes("-ui"))assert(data.length < 128 * 1024);
}
assert(readFileSync(join(assets,"fonts","noto-color-emoji-license.txt"),"utf8").includes("Open Font License"));
const files = readdirSync(join(assets, "pkg")).filter((f) => f.endsWith(".wasm"));
assert.equal(files.length, 11);
assert(files.includes("projects.wasm"));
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
console.log("Verified the home entry point and all eleven linked WebAssembly modules.");
