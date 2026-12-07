import {
  opComputeLayoutRust,
  opCreateStarterRust,
  opExportCodeRust,
  opExtractFromMarkdownRust,
  opExtractTextIndexRust,
  opFormatMarkdownBlockRust,
  opGenerateOfflineRust,
  opLintRust,
  opRenderSvgRust,
  opWcagContrastRust,
} from "@zseven-w/openlark-wasm";

export type OpTemplateKind =
  | "ui-card"
  | "mobile-screen"
  | "landing-hero"
  | "architecture-diagram"
  | "component-kit"
  | string;

export type OpCodeTarget = "html" | "react" | "css" | "arkts" | string;

export interface OpDocumentJson {
  version?: string | number;
  name: string;
  pages: Array<{ id: string; name: string; children?: unknown[] }>;
  variables?: Record<string, unknown>;
  [key: string]: unknown;
}

export interface OpLintIssue {
  rule: string;
  severity: "error" | "warning" | "info" | string;
  node_id: string;
  message: string;
}

export interface OpResolvedNode {
  id: string;
  name?: string;
  kind?: string;
  x: number;
  y: number;
  width: number;
  height: number;
  [key: string]: unknown;
}

export class OpenPencilDocument {
  private doc: OpDocumentJson;

  private constructor(doc: OpDocumentJson) {
    this.doc = structuredClone(doc);
  }

  static createStarter(kind: OpTemplateKind = "ui-card"): OpenPencilDocument {
    return new OpenPencilDocument(opCreateStarterRust<OpDocumentJson>(kind));
  }

  static fromJson(doc: OpDocumentJson | string): OpenPencilDocument {
    const parsed = typeof doc === "string" ? (JSON.parse(doc) as OpDocumentJson) : doc;
    return new OpenPencilDocument(parsed);
  }

  static fromMarkdown(markdown: string): OpenPencilDocument[] {
    const extracted = opExtractFromMarkdownRust<{ docs: OpDocumentJson[]; designRefs: number[] }>(
      markdown,
    );
    return extracted.docs.map((d) => new OpenPencilDocument(d));
  }

  static generateOffline(
    prompt: string,
    base?: OpenPencilDocument,
    pageIdx = 0,
  ): { document: OpenPencilDocument; summary: string } {
    const res = opGenerateOfflineRust<{ doc: OpDocumentJson; summary: string }>(
      prompt,
      base ? base.toJson() : undefined,
      pageIdx,
    );
    return { document: new OpenPencilDocument(res.doc), summary: res.summary };
  }

  toJson(): OpDocumentJson {
    return structuredClone(this.doc);
  }

  computeLayout(pageIdx = 0): OpResolvedNode[] {
    return opComputeLayoutRust<OpResolvedNode[]>(this.doc, pageIdx);
  }

  renderSvg(pageIdx = 0): string {
    return opRenderSvgRust(this.doc, pageIdx);
  }

  exportCode(target: OpCodeTarget = "react", pageIdx = 0): string {
    return opExportCodeRust(this.doc, pageIdx, target);
  }

  lint(pageIdx = 0): OpLintIssue[] {
    return opLintRust<OpLintIssue[]>(this.doc, pageIdx);
  }

  extractTextIndex(): string {
    return opExtractTextIndexRust(this.doc);
  }

  toMarkdownBlock(): string {
    return opFormatMarkdownBlockRust(this.doc);
  }
}

export function wcagContrast(fgHex: string, bgHex: string): number | undefined {
  return opWcagContrastRust(fgHex, bgHex);
}
