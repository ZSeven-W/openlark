import {
  autoLayoutRust,
  exportMindMapToXmindRust,
  fromMermaidRust,
  parseXmindToMindMapRust,
  renderBoardSvgRust,
  toMermaidRust,
  wikiKgToBoardRust,
  wikiKgToMermaidRust,
} from "@zseven-w/openlark-wasm";
import type { FlowGraph, FlowNode } from "./model.js";

export interface CodeKnowledgeGraphLike {
  name?: string;
  nodes?: unknown[];
  edges?: unknown[];
  [key: string]: unknown;
}

interface RustWhiteboardDoc {
  nodes: Array<{
    id: string;
    label: string;
    x: number;
    y: number;
    w: number;
    h: number;
    colorHex?: string;
    kind?: string;
  }>;
  edges: Array<{
    from: string;
    to: string;
    label?: string;
  }>;
}

function mapShape(kind?: string): FlowNode["shape"] {
  if (
    kind === "diamond" ||
    kind === "ellipse" ||
    kind === "rect" ||
    kind === "hexagon" ||
    kind === "cylinder" ||
    kind === "document"
  ) {
    return kind;
  }
  if (kind === "pill" || kind === "terminator") return "terminator";
  if (kind === "circle") return "ellipse";
  return "round";
}

export function codeKnowledgeGraphToMermaid(kg: CodeKnowledgeGraphLike, maxNodes = 64): string {
  return wikiKgToMermaidRust(kg, maxNodes);
}

export function codeKnowledgeGraphToBoard(kg: CodeKnowledgeGraphLike, maxNodes = 64): FlowGraph {
  const wb = wikiKgToBoardRust<RustWhiteboardDoc>(kg, 1, maxNodes);
  return {
    theme: "feishu",
    nodes: wb.nodes.map((n) => ({
      id: n.id,
      x: n.x,
      y: n.y,
      w: n.w,
      h: n.h,
      shape: mapShape(n.kind),
      text: n.label,
      fill: n.colorHex,
    })),
    edges: wb.edges.map((e, i) => ({
      id: `kg_edge_${i}`,
      from: e.from,
      to: e.to,
      label: e.label,
    })),
  };
}

export {
  autoLayoutRust,
  exportMindMapToXmindRust,
  fromMermaidRust,
  parseXmindToMindMapRust,
  renderBoardSvgRust,
  toMermaidRust,
};
