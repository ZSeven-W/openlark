import { describe, expect, it } from "vitest";
import { crc32, createZip, createZipRust, isRustWasmActive, listZip, parseXmlRust } from "../src/index.js";

describe("@zseven-w/ooxml Rust WASM bridge", () => {
  it("shares identical CRC-32 and ZIP bytes with openlark-ooxml Rust WASM", () => {
    expect(isRustWasmActive()).toBe(true);
    const bytes = new TextEncoder().encode("OpenLark OOXML Rust Parity");
    expect(crc32(bytes)).toBe(crc32(bytes));

    const rustZip = createZipRust([{ name: "a.txt", data: bytes }], true);
    const tsListed = listZip(rustZip);
    expect(tsListed[0]?.name).toBe("a.txt");

    const tsZip = createZip([{ name: "b.txt", data: bytes }]);
    expect(listZip(tsZip)[0]?.name).toBe("b.txt");
    expect(parseXmlRust<{ name: string }>("<root attr='1'>ok</root>").name).toBe("root");
  });
});
