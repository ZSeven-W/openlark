import { describe, expect, it } from "vitest";
import { wikiReverseCodebaseRust } from "@zseven-w/openlark-wasm";
import {
  Board,
  codeKnowledgeGraphToMermaid,
  fromMermaidRust,
  renderBoardSvgRust,
} from "../src/index.js";

describe("@zseven-w/whiteboard-sdk Rust WASM bridge", () => {
  it("converts CodeKnowledgeGraph into an editable Board instance", () => {
    const rev = wikiReverseCodebaseRust<{ outcome: { wiki: { knowledgeGraph: Record<string, unknown> } } }>(
      [
        { relPath: "Cargo.toml", content: '[package]\nname = "kg-demo"\nversion = "0.1.0"' },
        { relPath: "src/lib.rs", content: "pub struct GraphEngine;\npub fn compile() {}" },
      ],
      { name: "KG Demo" },
    );
    const kg = rev.outcome.wiki.knowledgeGraph;
    expect(codeKnowledgeGraphToMermaid(kg)).toContain("flowchart");

    const board = Board.fromCodeKnowledgeGraph(kg);
    expect(board.inspect().nodeCount).toBeGreaterThan(0);
    expect(board.verify().filter((d) => d.severity === "error")).toHaveLength(0);
    expect(renderBoardSvgRust(fromMermaidRust("flowchart TD\nA-->B"))).toContain("<svg");
  });
});
