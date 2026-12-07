import { OpenPencilDocument, type OpCodeTarget } from "./openpencil.js";

export interface OpenPencilToolDef {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
}

export function createOpenPencilTools(initialDoc?: OpenPencilDocument) {
  let doc = initialDoc ?? OpenPencilDocument.createStarter("ui-card");

  const tools: OpenPencilToolDef[] = [
    {
      name: "op_inspect",
      description: "Inspect OpenPencil pages, resolved layout nodes, and text index.",
      inputSchema: { type: "object", properties: { pageIndex: { type: "number" } } },
    },
    {
      name: "op_render_svg",
      description: "Render an OpenPencil page to deterministic SVG.",
      inputSchema: { type: "object", properties: { pageIndex: { type: "number" } } },
    },
    {
      name: "op_export_code",
      description: "Export OpenPencil page to HTML+Tailwind, React JSX, CSS Vars, or ArkTS.",
      inputSchema: {
        type: "object",
        properties: { target: { type: "string" }, pageIndex: { type: "number" } },
      },
    },
    {
      name: "op_lint",
      description: "Run WCAG contrast, touch target, token, and coordinate lint checks.",
      inputSchema: { type: "object", properties: { pageIndex: { type: "number" } } },
    },
    {
      name: "op_generate",
      description: "Generate or refine an OpenPencil layout offline from a natural language prompt.",
      inputSchema: {
        type: "object",
        required: ["prompt"],
        properties: { prompt: { type: "string" }, pageIndex: { type: "number" } },
      },
    },
  ];

  function execute(name: string, args: Record<string, unknown> = {}): unknown {
    const pageIdx = typeof args.pageIndex === "number" ? args.pageIndex : 0;
    switch (name) {
      case "op_inspect":
        return {
          name: doc.toJson().name,
          pageCount: doc.toJson().pages.length,
          nodes: doc.computeLayout(pageIdx),
          textIndex: doc.extractTextIndex(),
        };
      case "op_render_svg":
        return { svg: doc.renderSvg(pageIdx) };
      case "op_export_code": {
        const target = (typeof args.target === "string" ? args.target : "react") as OpCodeTarget;
        return { target, code: doc.exportCode(target, pageIdx) };
      }
      case "op_lint":
        return { issues: doc.lint(pageIdx) };
      case "op_generate": {
        const prompt = String(args.prompt ?? "");
        const res = OpenPencilDocument.generateOffline(prompt, doc, pageIdx);
        doc = res.document;
        return { summary: res.summary, doc: doc.toJson() };
      }
      default:
        throw new Error(`Unknown OpenPencil tool: ${name}`);
    }
  }

  return {
    tools,
    execute,
    getDocument: () => doc,
  };
}
