/**
 * Zero-dependency HTTP/REST client for `openlark-server` (OpenPencil, Noema Memory, LLM-Wiki, Docs, Boards, MCP).
 * Uses structural types so consumers compile under `--lib ES2022` without DOM lib requirements.
 */

export interface FetchResponseLike {
  readonly ok: boolean;
  readonly status: number;
  readonly headers: { get(name: string): string | null };
  text(): Promise<string>;
  json(): Promise<unknown>;
}

export type FetchLike = (
  input: string,
  init?: { method?: string; headers?: Record<string, string>; body?: string },
) => Promise<FetchResponseLike>;

export interface OpenLarkClientOptions {
  baseUrl: string;
  token?: string;
  fetchImpl?: FetchLike;
  headers?: Record<string, string>;
}

export class OpenLarkClient {
  private readonly baseUrl: string;
  private readonly token?: string;
  private readonly fetchFn: FetchLike;
  private readonly extraHeaders: Record<string, string>;

  constructor(options: OpenLarkClientOptions) {
    this.baseUrl = options.baseUrl.replace(/\/+$/, "");
    this.token = options.token;
    const defaultFetch = (globalThis as { fetch?: FetchLike }).fetch;
    if (!options.fetchImpl && !defaultFetch) {
      throw new Error("OpenLarkClient requires global `fetch` or `options.fetchImpl`.");
    }
    this.fetchFn = options.fetchImpl ?? defaultFetch!;
    this.extraHeaders = options.headers ?? {};
  }

  private async request<T>(method: string, path: string, body?: unknown): Promise<T> {
    const headers: Record<string, string> = {
      ...this.extraHeaders,
    };
    if (this.token) {
      headers.Authorization = `Bearer ${this.token}`;
    }
    if (body !== undefined) {
      headers["Content-Type"] = "application/json";
    }
    const res = await this.fetchFn(`${this.baseUrl}${path}`, {
      method,
      headers,
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });
    if (!res.ok) {
      const text = await res.text().catch(() => "");
      throw new Error(`OpenLark API ${method} ${path} failed (${res.status}): ${text}`);
    }
    const contentType = res.headers.get("content-type") ?? "";
    if (contentType.includes("application/json")) {
      return (await res.json()) as T;
    }
    return (await res.text()) as unknown as T;
  }

  healthz(): Promise<{ ok: boolean }> {
    return this.request("GET", "/healthz");
  }

  // OpenPencil Designs
  listDesigns(): Promise<unknown[]> {
    return this.request("GET", "/api/designs");
  }
  getDesign(id: string | number): Promise<unknown> {
    return this.request("GET", `/api/designs/${id}`);
  }
  createDesign(payload: Record<string, unknown>): Promise<unknown> {
    return this.request("POST", "/api/designs", payload);
  }
  updateDesign(id: string | number, payload: Record<string, unknown>): Promise<unknown> {
    return this.request("PUT", `/api/designs/${id}`, payload);
  }
  exportDesignCode(id: string | number, target = "react"): Promise<unknown> {
    return this.request("GET", `/api/designs/${id}/code?target=${encodeURIComponent(target)}`);
  }
  lintDesign(id: string | number): Promise<unknown> {
    return this.request("GET", `/api/designs/${id}/lint`);
  }
  aiGenerateDesign(id: string | number, prompt: string): Promise<unknown> {
    return this.request("POST", `/api/designs/${id}/ai-generate`, { prompt });
  }

  // Noema Memory
  getNoemaState(): Promise<unknown> {
    return this.request("GET", "/api/noema/state");
  }
  remember(payload: Record<string, unknown>): Promise<unknown> {
    return this.request("POST", "/api/noema/remember", payload);
  }
  reviewCandidate(candidateId: string, action: Record<string, unknown>): Promise<unknown> {
    return this.request("POST", `/api/noema/review/${encodeURIComponent(candidateId)}`, action);
  }
  recall(query: string, budgetTokens = 1200, limit = 8): Promise<unknown> {
    return this.request("POST", "/api/noema/recall", { query, budgetTokens, limit });
  }
  getNoemaCatalog(): Promise<unknown> {
    return this.request("GET", "/api/noema/catalog");
  }

  // Wiki Spaces & Knowledge Graph Boards
  listWikiSpaces(): Promise<unknown> {
    return this.request("GET", "/api/wiki/spaces");
  }
  getBoard(id: string | number): Promise<unknown> {
    return this.request("GET", `/api/boards/${id}`);
  }
  putBoard(id: string | number, payload: Record<string, unknown>): Promise<unknown> {
    return this.request("PUT", `/api/boards/${id}`, payload);
  }

  // Streamable HTTP MCP
  callMcp(method: string, params?: Record<string, unknown>, id: number | string = 1): Promise<unknown> {
    return this.request("POST", "/api/mcp", { jsonrpc: "2.0", id, method, params });
  }
}
