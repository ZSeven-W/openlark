import {
  noemaContainsSecretRust,
  noemaDistillDocRust,
  noemaForgetMemoryRust,
  noemaFusionRecallRust,
  noemaNewStateRust,
  noemaPageIndexRust,
  noemaReviewDecideRust,
  noemaSubmitCandidateRust,
} from "@zseven-w/openlark-wasm";

export interface NoemaStateJson {
  memories: Array<{ id: string; body: string; status: string; [key: string]: unknown }>;
  candidates: Array<{ id: string; body: string; status: string; [key: string]: unknown }>;
  auditLog?: unknown[];
  writePolicy?: string;
  [key: string]: unknown;
}

export interface NoemaRecallPack {
  query: string;
  totalMemories: number;
  usedTokens: number;
  budgetTokens: number;
  hits: Array<{ id: string; body: string; score: number; [key: string]: unknown }>;
  engine: string;
}

export class NoemaMemory {
  private state: NoemaStateJson;

  constructor(initialState?: NoemaStateJson) {
    this.state = initialState
      ? structuredClone(initialState)
      : noemaNewStateRust<NoemaStateJson>();
  }

  static containsSecretMaterial(text: string): boolean {
    return noemaContainsSecretRust(text);
  }

  getState(): NoemaStateJson {
    return structuredClone(this.state);
  }

  submitCandidate(
    req: {
      text: string;
      scope?: string;
      kind?: string;
      sensitivity?: string;
      tags?: string[];
      entities?: string[];
      sourceDocId?: number;
      sourceDocTitle?: string;
      confidence?: number;
      importance?: number;
    },
    actor = "wiki-sdk",
    nowLabel = new Date().toISOString(),
  ): { route: string; candidate_id?: string; memory_id?: string; reason?: string } {
    const res = noemaSubmitCandidateRust<
      NoemaStateJson,
      { route: string; candidate_id?: string; memory_id?: string; reason?: string }
    >(this.state, req, actor, nowLabel);
    this.state = res.state;
    return res.outcome;
  }

  reviewDecide(
    candidateId: string,
    action:
      | { action: "accept" }
      | { action: "reject"; reason?: string }
      | { action: "edit"; body: string; reason?: string }
      | { action: "merge"; target_memory_id: string; reason?: string },
    actor = "wiki-sdk",
    nowLabel = new Date().toISOString(),
  ): unknown {
    const res = noemaReviewDecideRust(this.state, candidateId, action, actor, nowLabel);
    this.state = res.state;
    return res.outcome;
  }

  fusionRecall(query: string, budgetTokens = 1200, limit = 8): NoemaRecallPack {
    return noemaFusionRecallRust<NoemaRecallPack>(this.state, {
      query,
      budgetTokens,
      limit,
    });
  }

  distillDoc(
    docId: number,
    docTitle: string,
    markdown: string,
    actor = "wiki-sdk",
    nowLabel = new Date().toISOString(),
  ): unknown {
    const res = noemaDistillDocRust(this.state, docId, docTitle, markdown, actor, nowLabel);
    this.state = res.state;
    return res.outcome;
  }

  forgetMemory(
    memoryId: string,
    hard = false,
    actor = "wiki-sdk",
    nowLabel = new Date().toISOString(),
  ): string {
    const res = noemaForgetMemoryRust(this.state, memoryId, hard, actor, nowLabel);
    this.state = res.state;
    return res.mode;
  }

  pageIndex(): unknown {
    return noemaPageIndexRust(this.state);
  }
}
