import {
  wikiExtractWikilinksRust,
  wikiKgToBoardRust,
  wikiKgToMermaidRust,
  wikiLintRust,
  wikiNormalizeSlugRust,
  wikiQueryRust,
  wikiReverseCodebaseRust,
} from "@zseven-w/openlark-wasm";
import { NoemaMemory, type NoemaStateJson } from "./noema.js";

export interface CodebaseFileInput {
  relPath: string;
  content: string;
}

export interface ReverseCodebaseOptions {
  name?: string;
  repoRoot?: string;
  nowLabel?: string;
  autoAcceptMemories?: boolean;
}

export interface LlmWikiJson {
  name: string;
  description: string;
  repoRoot?: string | null;
  schemaMarkdown: string;
  sources: Array<{ path: string; fingerprint: string; language: string; lineCount: number }>;
  pages: Array<{ slug: string; title: string; summary: string; bodyMarkdown: string; links: string[]; tags: string[] }>;
  log: unknown[];
  knowledgeGraph: Record<string, unknown>;
}

export interface ReverseCodebaseOutcome {
  wiki: LlmWikiJson;
  filesAnalyzed: number;
  modulesDetected: number;
  symbolsExtracted: number;
  routesDetected: number;
  graphNodes: number;
  graphEdges: number;
  memoriesQueued: number;
  memoriesAutoAccepted: number;
  secretsRejected: number;
}

export interface ReverseCodebaseBundle {
  outcome: ReverseCodebaseOutcome;
  noema: NoemaStateJson;
  mermaid: string;
  whiteboard: unknown;
  indexMarkdown: string;
}

export class LlmWikiSession {
  private wiki: LlmWikiJson;
  readonly noema: NoemaMemory;

  constructor(wiki: LlmWikiJson, noema?: NoemaMemory | NoemaStateJson) {
    this.wiki = structuredClone(wiki);
    this.noema =
      noema instanceof NoemaMemory ? noema : new NoemaMemory(noema);
  }

  getWiki(): LlmWikiJson {
    return structuredClone(this.wiki);
  }

  getKnowledgeGraph(): Record<string, unknown> {
    return structuredClone(this.wiki.knowledgeGraph);
  }

  lint(nowLabel = new Date().toISOString()): {
    healthy: boolean;
    totalPages: number;
    brokenLinks: number;
    orphanPages: number;
    issues: unknown[];
  } {
    const res = wikiLintRust<{ wiki: LlmWikiJson; report: { healthy: boolean; totalPages: number; brokenLinks: number; orphanPages: number; issues: unknown[] } }>(
      this.wiki,
      nowLabel,
    );
    this.wiki = res.wiki;
    return res.report;
  }

  query(
    question: string,
    fileBack = false,
    nowLabel = new Date().toISOString(),
  ): {
    query: string;
    answerMarkdown: string;
    matchedPages: string[];
    memoryHits: unknown[];
    filedPageSlug?: string | null;
  } {
    const res = wikiQueryRust<{
      wiki: LlmWikiJson;
      result: {
        query: string;
        answerMarkdown: string;
        matchedPages: string[];
        memoryHits: unknown[];
        filedPageSlug?: string | null;
      };
    }>(this.wiki, question, this.noema.getState(), fileBack, nowLabel);
    this.wiki = res.wiki;
    return res.result;
  }

  toMermaid(maxNodes = 64): string {
    return wikiKgToMermaidRust(this.wiki.knowledgeGraph, maxNodes);
  }

  toBoardGraph(docId = 1, maxNodes = 64): unknown {
    return wikiKgToBoardRust(this.wiki.knowledgeGraph, docId, maxNodes);
  }
}

export function reverseEngineerCodebase(
  files: CodebaseFileInput[],
  options: ReverseCodebaseOptions = {},
  noema?: NoemaMemory,
): ReverseCodebaseBundle & { session: LlmWikiSession } {
  const bundle = wikiReverseCodebaseRust<ReverseCodebaseBundle>(
    files,
    options,
    noema ? noema.getState() : undefined,
  );
  const nextNoema = new NoemaMemory(bundle.noema);
  const session = new LlmWikiSession(bundle.outcome.wiki, nextNoema);
  return { ...bundle, session };
}

export function extractWikilinks(markdown: string): string[] {
  return wikiExtractWikilinksRust(markdown);
}

export function normalizeSlug(raw: string): string {
  return wikiNormalizeSlugRust(raw);
}
