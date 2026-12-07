import {
  buildDocxRust,
  opExtractFromMarkdownRust,
  opFormatMarkdownBlockRust,
  parseDocxRust,
  parseMarkdownRust,
  toMarkdownRust,
} from "@zseven-w/openlark-wasm";

export function extractOpenPencilBlocks<T = { docs: unknown[]; designRefs: number[] }>(
  markdown: string,
): T {
  return opExtractFromMarkdownRust<T>(markdown);
}

export function formatOpenPencilBlock(opDoc: unknown): string {
  return opFormatMarkdownBlockRust(opDoc);
}

export { buildDocxRust, parseDocxRust, parseMarkdownRust, toMarkdownRust };
