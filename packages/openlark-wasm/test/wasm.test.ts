import { describe, expect, it } from "vitest";
import {
  WasmDoc,
  autoLayoutRust,
  buildDocxRust,
  crc32Rust,
  createZipRust,
  decodeClientMsgRust,
  encodeClientMsgRust,
  evalSheetRust,
  exportSlidesToPptxRust,
  fromMermaidRust,
  isWasmReady,
  listLocalToolsRust,
  listZipRust,
  noemaContainsSecretRust,
  noemaFusionRecallRust,
  noemaNewStateRust,
  noemaReviewDecideRust,
  noemaSubmitCandidateRust,
  opCreateStarterRust,
  opExportCodeRust,
  opLintRust,
  opRenderSvgRust,
  parseDocxRust,
  parsePptxToSlidesRust,
  readZipEntryRust,
  wikiLintRust,
  wikiQueryRust,
  wikiReverseCodebaseRust,
} from "../src/index.js";

describe("@zseven-w/openlark-wasm", () => {
  it("auto-initializes synchronously in Node.js and handles OOXML/Formula", () => {
    expect(isWasmReady()).toBe(true);
    const data = new TextEncoder().encode("OpenLark WASM");
    expect(crc32Rust(data)).toBeGreaterThan(0);

    const zip = createZipRust([{ name: "note.txt", data }], true);
    expect(listZipRust(zip).some((e) => e.name === "note.txt")).toBe(true);
    expect(new TextDecoder().decode(readZipEntryRust(zip, "note.txt"))).toBe("OpenLark WASM");

    const docx = buildDocxRust([{ type: "paragraph", text: "Hello Rust DOCX" }], "Doc");
    const parsedDocx = parseDocxRust<{ blocks: Array<{ text: string }> }>(docx);
    expect(parsedDocx.blocks[0].text).toBe("Hello Rust DOCX");

    const pptx = exportSlidesToPptxRust([{ title: "Slide 1", body: "Rust", shapes: [] }]);
    const parsedPptx = parsePptxToSlidesRust<{ pages: Array<{ title: string }> }>(pptx);
    expect(parsedPptx.pages[0].title).toBe("Slide 1");

    const sheet = evalSheetRust({ "0:0": "12", "1:0": "8", "2:0": "=SUM(A1:A2)*2" });
    expect(sheet["2:0"]).toBe(40);

    const graph = autoLayoutRust<{ nodes: unknown[]; edges: unknown[] }>(
      fromMermaidRust("flowchart LR\nA[CLI] --> B[KG]"),
      "LR",
    );
    expect(graph.nodes.length).toBeGreaterThanOrEqual(2);
  });

  it("runs CRDT WasmDoc and binary protocol roundtrip", () => {
    const doc = new WasmDoc(1);
    const created = JSON.parse(doc.create_block("paragraph", WasmDoc.root_key(), 0)) as { key: string };
    doc.insert_text(created.key, 0, "CRDT Sync");
    expect(doc.text(created.key)).toBe("CRDT Sync");

    const snap = doc.encode_snapshot();
    const doc2 = WasmDoc.restore_snapshot(2, snap);
    expect(doc2.text(created.key)).toBe("CRDT Sync");
    doc.free();
    doc2.free();

    const wire = encodeClientMsgRust({ type: "hello", docId: 42, clientId: 1, lastSeq: 0 });
    const decoded = decodeClientMsgRust<{ type: string; docId: number }>(wire);
    expect(decoded).toMatchObject({ type: "hello", docId: 42 });
  });

  it("powers OpenPencil, Noema secret gate, and LLM-Wiki codebase reverse engineering", () => {
    const opDoc = opCreateStarterRust("ui-card");
    expect(opRenderSvgRust(opDoc)).toContain("<svg");
    expect(opExportCodeRust(opDoc, 0, "react")).toContain("export function");
    expect(Array.isArray(opLintRust(opDoc))).toBe(true);

    expect(noemaContainsSecretRust("sk-proj-secretkeyvalue1234567890")).toBe(true);
    let state = noemaNewStateRust<Record<string, unknown>>();
    const blocked = noemaSubmitCandidateRust(state, { text: "OPENAI_API_KEY=sk-proj-abcdef1234567890" });
    expect((blocked.outcome as { route: string }).route).toBe("rejected_secret");

    const queued = noemaSubmitCandidateRust(state, { text: "Use pure Rust WASM for SDK codecs." });
    state = queued.state;
    const candId = (queued.outcome as { candidate_id: string }).candidate_id;
    const accepted = noemaReviewDecideRust(state, candId, { action: "accept" });
    state = accepted.state;
    const recalled = noemaFusionRecallRust<{ hits: unknown[] }>(state, { query: "Rust WASM" });
    expect(recalled.hits.length).toBeGreaterThan(0);

    const rev = wikiReverseCodebaseRust<{
      outcome: { wiki: unknown; graphNodes: number };
      mermaid: string;
      whiteboard: { nodes: unknown[] };
    }>(
      [
        { relPath: "Cargo.toml", content: '[package]\nname = "openlark"\nversion = "0.1.0"' },
        { relPath: "src/lib.rs", content: "pub struct OpenPencil;\npub fn render() {}" },
      ],
      { name: "OpenLark", autoAcceptMemories: true },
    );
    expect(rev.outcome.graphNodes).toBeGreaterThan(0);
    expect(rev.mermaid).toContain("flowchart");
    expect(rev.whiteboard.nodes.length).toBeGreaterThan(0);
    expect(wikiLintRust(rev.outcome.wiki)).toBeTruthy();
    expect(wikiQueryRust(rev.outcome.wiki, "OpenPencil")).toBeTruthy();
    expect(listLocalToolsRust().length).toBe(19);
  });
});
