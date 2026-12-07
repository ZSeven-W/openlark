import {
  crc32Rust,
  createZipRust,
  deflateRawRust,
  escapeXmlRust,
  inflateRawRust,
  initOpenLarkWasm,
  isWasmReady,
  listZipRust,
  parseXmlRust,
  readZipEntryRust,
  type ZipEntryInput,
  type ZipEntryMeta,
} from "@zseven-w/openlark-wasm";

export async function initRustWasm(input?: Parameters<typeof initOpenLarkWasm>[0]): Promise<void> {
  await initOpenLarkWasm(input);
}

export function isRustWasmActive(): boolean {
  return isWasmReady();
}

export {
  crc32Rust,
  createZipRust,
  deflateRawRust,
  escapeXmlRust,
  inflateRawRust,
  listZipRust,
  parseXmlRust,
  readZipEntryRust,
  type ZipEntryInput as RustZipEntryInput,
  type ZipEntryMeta,
};
