import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const wasmOut = join(root, "target", "wasm32-unknown-unknown", "release", "openlark_wasm.wasm");
const pkgDir = join(root, "packages", "openlark-wasm", "pkg");

mkdirSync(pkgDir, { recursive: true });

execFileSync(
  "cargo",
  ["build", "-p", "openlark-wasm", "--target", "wasm32-unknown-unknown", "--release"],
  { cwd: root, stdio: "inherit" },
);

execFileSync(
  "wasm-bindgen",
  ["--target", "web", "--out-dir", pkgDir, wasmOut],
  { cwd: root, stdio: "inherit" },
);

const bgWasm = join(pkgDir, "openlark_wasm_bg.wasm");
try {
  execFileSync("wasm-opt", ["-Oz", bgWasm, "-o", bgWasm], { stdio: "inherit" });
} catch {
  // wasm-opt is optional in CI environments without binaryen installed
}

if (!existsSync(join(pkgDir, "openlark_wasm.js")) || !existsSync(bgWasm)) {
  throw new Error("wasm-bindgen did not emit openlark_wasm.js / openlark_wasm_bg.wasm");
}

const rawBytes = readFileSync(bgWasm);
const gzBytes = gzipSync(rawBytes);
console.log(
  `Built openlark-wasm (${(statSync(bgWasm).size / 1024).toFixed(1)} KB raw, ${(gzBytes.length / 1024).toFixed(1)} KB gzip) -> packages/openlark-wasm/pkg/`,
);
