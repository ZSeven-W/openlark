import { describe, expect, it } from "vitest";
import { opCreateStarterRust } from "@zseven-w/openlark-wasm";
import {
  buildDocxRust,
  extractOpenPencilBlocks,
  formatOpenPencilBlock,
  parseDocxRust,
} from "../src/index.js";

describe("@zseven-w/doc-sdk Rust WASM bridge", () => {
  it("extracts and formats OpenPencil blocks in markdown and builds DOCX via Rust", () => {
    const starter = opCreateStarterRust("ui-card");
    const blockMd = formatOpenPencilBlock(starter);
    expect(blockMd).toContain("```openpencil");
    const extracted = extractOpenPencilBlocks(blockMd);
    expect(extracted.docs.length).toBe(1);

    const docx = buildDocxRust([{ type: "paragraph", text: "Doc SDK Rust" }], "Specs");
    const parsed = parseDocxRust<{ blocks: Array<{ text: string }> }>(docx);
    expect(parsed.blocks[0].text).toBe("Doc SDK Rust");
  });
});
