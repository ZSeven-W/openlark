import { NoemaMemory } from "./noema.js";
import { LlmWikiSession } from "./wiki.js";

export interface WikiToolDef {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
}

export function createWikiTools(session: LlmWikiSession, noema: NoemaMemory = session.noema) {
  const tools: WikiToolDef[] = [
    {
      name: "wiki_query",
      description: "Query compiled LLM-Wiki pages + Noema 3-source RRF recall.",
      inputSchema: {
        type: "object",
        required: ["question"],
        properties: { question: { type: "string" }, fileBack: { type: "boolean" } },
      },
    },
    {
      name: "wiki_lint",
      description: "Run LLM-Wiki health checks for broken wikilinks, orphan pages, and empty summaries.",
      inputSchema: { type: "object", properties: {} },
    },
    {
      name: "wiki_kg_mermaid",
      description: "Render the repository's Code Knowledge Graph as a Mermaid flowchart.",
      inputSchema: { type: "object", properties: { maxNodes: { type: "number" } } },
    },
    {
      name: "noema_recall",
      description: "Recall relevant verified Noema memories under a token budget.",
      inputSchema: {
        type: "object",
        required: ["query"],
        properties: { query: { type: "string" }, budgetTokens: { type: "number" }, limit: { type: "number" } },
      },
    },
    {
      name: "noema_remember",
      description: "Submit a candidate memory into Noema with automatic secret-material blocking.",
      inputSchema: {
        type: "object",
        required: ["text"],
        properties: { text: { type: "string" }, tags: { type: "array" } },
      },
    },
  ];

  function execute(name: string, args: Record<string, unknown> = {}): unknown {
    switch (name) {
      case "wiki_query":
        return session.query(String(args.question ?? ""), Boolean(args.fileBack));
      case "wiki_lint":
        return session.lint();
      case "wiki_kg_mermaid":
        return {
          mermaid: session.toMermaid(typeof args.maxNodes === "number" ? args.maxNodes : 64),
        };
      case "noema_recall":
        return noema.fusionRecall(
          String(args.query ?? ""),
          typeof args.budgetTokens === "number" ? args.budgetTokens : 1200,
          typeof args.limit === "number" ? args.limit : 8,
        );
      case "noema_remember":
        return noema.submitCandidate({
          text: String(args.text ?? ""),
          tags: Array.isArray(args.tags) ? (args.tags as string[]) : undefined,
        });
      default:
        throw new Error(`Unknown wiki/noema tool: ${name}`);
    }
  }

  return { tools, execute };
}
