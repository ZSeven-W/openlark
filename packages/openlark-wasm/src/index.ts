import { wasm } from "./loader.js";
import { WasmDoc as RawWasmDoc } from "../pkg/openlark_wasm.js";

export {
  initOpenLarkWasm,
  initOpenLarkWasmSync,
  isWasmReady,
  tryAutoInitNodeSync,
  type OpenLarkWasmBindings,
  type WasmInitInput,
  type WasmSyncInitInput,
} from "./loader.js";
export {
  OpenLarkClient,
  type FetchLike,
  type FetchResponseLike,
  type OpenLarkClientOptions,
} from "./client.js";

export interface WasmDocInstance {
  free(): void;
  apply_ops_bytes(bytes: Uint8Array | number[]): number;
  create_block(block_type: string, parent_key: string, index: number): string;
  delete_block(block_key: string): string;
  delete_text(block_key: string, offset: number, len: number): string;
  encode_snapshot(): Uint8Array;
  insert_text(block_key: string, offset: number, text: string): string;
  set_prop(block_key: string, key: string, value: string): string;
  text(block_key: string): string;
  view_json(): string;
}

export interface WasmDocConstructor {
  new (client_id: number): WasmDocInstance;
  restore_snapshot(client_id: number, bytes: Uint8Array | number[]): WasmDocInstance;
  root_key(): string;
}

export const WasmDoc: WasmDocConstructor = RawWasmDoc as unknown as WasmDocConstructor;

const B64_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

function bytesToBase64(bytes: Uint8Array): string {
  const g = globalThis as { Buffer?: { from(b: Uint8Array): { toString(enc: string): string } } };
  if (g.Buffer) {
    return g.Buffer.from(bytes).toString("base64");
  }
  let out = "";
  for (let i = 0; i < bytes.length; i += 3) {
    const b0 = bytes[i];
    const b1 = i + 1 < bytes.length ? bytes[i + 1] : 0;
    const b2 = i + 2 < bytes.length ? bytes[i + 2] : 0;
    const triple = (b0 << 16) | (b1 << 8) | b2;
    out += B64_CHARS[(triple >>> 18) & 0x3f];
    out += B64_CHARS[(triple >>> 12) & 0x3f];
    out += i + 1 < bytes.length ? B64_CHARS[(triple >>> 6) & 0x3f] : "=";
    out += i + 2 < bytes.length ? B64_CHARS[triple & 0x3f] : "=";
  }
  return out;
}

export interface ZipEntryInput {
  name: string;
  data: Uint8Array;
}

export interface ZipEntryMeta {
  name: string;
  method: number;
  flags: number;
  crc: number;
  compressedSize: number;
  size: number;
  localOffset: number;
}

// 1. OOXML / ZIP / XML / CSV / Markdown / DOCX / XLSX / PPTX / Board (Rust-backed)
export function crc32Rust(data: Uint8Array): number {
  return wasm().wasm_crc32(data) >>> 0;
}

export function deflateRawRust(data: Uint8Array): Uint8Array {
  return wasm().wasm_deflate_raw(data);
}

export function inflateRawRust(data: Uint8Array, limit = 0): Uint8Array {
  return wasm().wasm_inflate_raw(data, limit);
}

export function createZipRust(entries: ZipEntryInput[], deflate = true): Uint8Array {
  const payload = entries.map((e) => ({ name: e.name, dataBase64: bytesToBase64(e.data) }));
  return wasm().wasm_create_zip_json(JSON.stringify(payload), deflate);
}

export function listZipRust(zipBytes: Uint8Array): ZipEntryMeta[] {
  return JSON.parse(wasm().wasm_list_zip_json(zipBytes)) as ZipEntryMeta[];
}

export function readZipEntryRust(zipBytes: Uint8Array, name: string): Uint8Array {
  return wasm().wasm_read_zip_entry(zipBytes, name);
}

export function escapeXmlRust(text: string): string {
  return wasm().wasm_escape_xml(text);
}

export function parseXmlRust<T = unknown>(xml: string): T {
  return JSON.parse(wasm().wasm_parse_xml_json(xml)) as T;
}

export function parseCsvRust(input: string): string[][] {
  return JSON.parse(wasm().wasm_parse_csv_json(input)) as string[][];
}

export function formatCsvRust(rows: string[][]): string {
  return wasm().wasm_format_csv_json(JSON.stringify(rows));
}

export function parseMarkdownRust<T = unknown[]>(md: string): T {
  return JSON.parse(wasm().wasm_parse_markdown_json(md)) as T;
}

export function toMarkdownRust(blocks: unknown[]): string {
  return wasm().wasm_to_markdown_json(JSON.stringify(blocks));
}

export function parseHtmlRust<T = unknown[]>(html: string): T {
  return JSON.parse(wasm().wasm_parse_html_json(html)) as T;
}

export function blocksToHtmlRust(blocks: unknown[]): string {
  return wasm().wasm_blocks_to_html_json(JSON.stringify(blocks));
}

export function buildDocxRust(blocks: unknown[], title = ""): Uint8Array {
  return wasm().wasm_build_docx_json(JSON.stringify(blocks), title);
}

export function parseDocxRust<T = unknown>(bytes: Uint8Array): T {
  return JSON.parse(wasm().wasm_parse_docx_json(bytes)) as T;
}

export function writeXlsxRust(workbook: unknown): Uint8Array {
  return wasm().wasm_write_xlsx_json(JSON.stringify(workbook));
}

export function readXlsxRust<T = unknown>(bytes: Uint8Array): T {
  return JSON.parse(wasm().wasm_read_xlsx_json(bytes)) as T;
}

export function exportSlidesToPptxRust(slides: unknown[]): Uint8Array {
  return wasm().wasm_export_slides_to_pptx_json(JSON.stringify(slides));
}

export function parsePptxToSlidesRust<T = unknown>(bytes: Uint8Array): T {
  return JSON.parse(wasm().wasm_parse_pptx_to_slides_json(bytes)) as T;
}

export function renderSlideSvgRust(slide: unknown): string {
  return wasm().wasm_render_slide_svg_json(JSON.stringify(slide));
}

export function fromMermaidRust<T = unknown>(mermaid: string): T {
  return JSON.parse(wasm().wasm_from_mermaid_json(mermaid)) as T;
}

export function toMermaidRust(graph: unknown): string {
  return wasm().wasm_to_mermaid_json(JSON.stringify(graph));
}

export function autoLayoutRust<T = unknown>(graph: unknown, direction: "TB" | "TD" | "LR" = "TD"): T {
  return JSON.parse(wasm().wasm_auto_layout_json(JSON.stringify(graph), direction)) as T;
}

export function renderBoardSvgRust(graph: unknown): string {
  return wasm().wasm_render_board_svg_json(JSON.stringify(graph));
}

export function exportMindMapToXmindRust(topics: unknown[]): Uint8Array {
  return wasm().wasm_export_mindmap_to_xmind_json(JSON.stringify(topics));
}

export function parseXmindToMindMapRust<T = unknown>(bytes: Uint8Array): T {
  return JSON.parse(wasm().wasm_parse_xmind_to_mindmap_json(bytes)) as T;
}

// 2. Collab Wire & FracIndex
export function encodeOpsRust(ops: unknown[]): Uint8Array {
  return wasm().wasm_encode_ops_json(JSON.stringify(ops));
}

export function decodeOpsRust<T = unknown[]>(bytes: Uint8Array): T {
  return JSON.parse(wasm().wasm_decode_ops_json(bytes)) as T;
}

export function encodeClientMsgRust(msg: unknown): Uint8Array {
  return wasm().wasm_encode_client_msg_json(JSON.stringify(msg));
}

export function decodeClientMsgRust<T = unknown>(bytes: Uint8Array): T {
  return JSON.parse(wasm().wasm_decode_client_msg_json(bytes)) as T;
}

export function encodeServerMsgRust(msg: unknown): Uint8Array {
  return wasm().wasm_encode_server_msg_json(JSON.stringify(msg));
}

export function decodeServerMsgRust<T = unknown>(bytes: Uint8Array): T {
  return JSON.parse(wasm().wasm_decode_server_msg_json(bytes)) as T;
}

export function keyBetweenRust(a?: string | null, b?: string | null): string {
  return wasm().wasm_key_between(a ?? "", b ?? "");
}

export function isValidKeyRust(key: string): boolean {
  return wasm().wasm_is_valid_key(key);
}

// 3. Formula & Base Engine
export function evalSheetRust(cells: Record<string, string>): Record<string, unknown> {
  return JSON.parse(wasm().wasm_eval_sheet_json(JSON.stringify(cells))) as Record<string, unknown>;
}

export function baseQueryRecordsRust<T = unknown>(
  fields: unknown[],
  records: unknown[],
  options: Record<string, unknown> = {},
): T {
  return JSON.parse(
    wasm().wasm_base_query_records_json(
      JSON.stringify(fields),
      JSON.stringify(records),
      JSON.stringify(options),
    ),
  ) as T;
}

export function baseImportCsvRust<T = unknown>(csv: string, tableName = "Table"): T {
  return JSON.parse(wasm().wasm_base_import_csv_json(csv, tableName)) as T;
}

export function baseExportCsvRust(snapshot: unknown, tableId: number): string {
  return wasm().wasm_base_export_csv_json(JSON.stringify(snapshot), tableId);
}

// 4. OpenPencil Engine
export function opCreateStarterRust<T = unknown>(kind = "ui-card"): T {
  return JSON.parse(wasm().wasm_op_create_starter_json(kind)) as T;
}

export function opComputeLayoutRust<T = unknown[]>(doc: unknown, pageIdx = 0): T {
  return JSON.parse(wasm().wasm_op_compute_layout_json(JSON.stringify(doc), pageIdx)) as T;
}

export function opRenderSvgRust(doc: unknown, pageIdx = 0): string {
  return wasm().wasm_op_render_svg(JSON.stringify(doc), pageIdx);
}

export function opExportCodeRust(doc: unknown, pageIdx = 0, target = "react"): string {
  return wasm().wasm_op_export_code(JSON.stringify(doc), pageIdx, target);
}

export function opLintRust<T = unknown[]>(doc: unknown, pageIdx = 0): T {
  return JSON.parse(wasm().wasm_op_lint_json(JSON.stringify(doc), pageIdx)) as T;
}

export function opGenerateOfflineRust<T = { doc: unknown; summary: string }>(
  prompt: string,
  baseDoc?: unknown,
  pageIdx = 0,
): T {
  return JSON.parse(
    wasm().wasm_op_generate_offline_json(
      prompt,
      baseDoc !== undefined ? JSON.stringify(baseDoc) : null,
      pageIdx,
    ),
  ) as T;
}

export function opExtractTextIndexRust(doc: unknown): string {
  return wasm().wasm_op_extract_text_index(JSON.stringify(doc));
}

export function opFormatMarkdownBlockRust(doc: unknown): string {
  return wasm().wasm_op_format_markdown_block(JSON.stringify(doc));
}

export function opExtractFromMarkdownRust<T = { docs: unknown[]; designRefs: number[] }>(
  markdown: string,
): T {
  return JSON.parse(wasm().wasm_op_extract_from_markdown_json(markdown)) as T;
}

export function opWcagContrastRust(fgHex: string, bgHex: string): number | undefined {
  return wasm().wasm_op_wcag_contrast(fgHex, bgHex);
}

// 5. Noema Memory Engine
export function noemaContainsSecretRust(text: string): boolean {
  return wasm().wasm_noema_contains_secret(text);
}

export function noemaNewStateRust<T = unknown>(): T {
  return JSON.parse(wasm().wasm_noema_new_state_json()) as T;
}

export function noemaSubmitCandidateRust<TState = unknown, TOutcome = unknown>(
  state: TState,
  req: Record<string, unknown>,
  actor = "ts-sdk",
  nowLabel = new Date().toISOString(),
): { state: TState; outcome: TOutcome } {
  return JSON.parse(
    wasm().wasm_noema_submit_candidate_json(JSON.stringify(state), JSON.stringify(req), actor, nowLabel),
  ) as { state: TState; outcome: TOutcome };
}

export function noemaReviewDecideRust<TState = unknown, TOutcome = unknown>(
  state: TState,
  candidateId: string,
  action: Record<string, unknown>,
  actor = "ts-sdk",
  nowLabel = new Date().toISOString(),
): { state: TState; outcome: TOutcome } {
  return JSON.parse(
    wasm().wasm_noema_review_decide_json(
      JSON.stringify(state),
      candidateId,
      JSON.stringify(action),
      actor,
      nowLabel,
    ),
  ) as { state: TState; outcome: TOutcome };
}

export function noemaFusionRecallRust<T = unknown>(state: unknown, req: Record<string, unknown>): T {
  return JSON.parse(
    wasm().wasm_noema_fusion_recall_json(JSON.stringify(state), JSON.stringify(req)),
  ) as T;
}

export function noemaDistillDocRust<TState = unknown, TOutcome = unknown>(
  state: TState,
  docId: number,
  docTitle: string,
  markdown: string,
  actor = "ts-sdk",
  nowLabel = new Date().toISOString(),
): { state: TState; outcome: TOutcome } {
  return JSON.parse(
    wasm().wasm_noema_distill_doc_json(
      JSON.stringify(state),
      docId,
      docTitle,
      markdown,
      actor,
      nowLabel,
    ),
  ) as { state: TState; outcome: TOutcome };
}

export function noemaForgetMemoryRust<TState = unknown>(
  state: TState,
  memoryId: string,
  hard = false,
  actor = "ts-sdk",
  nowLabel = new Date().toISOString(),
): { state: TState; mode: string } {
  return JSON.parse(
    wasm().wasm_noema_forget_memory_json(
      JSON.stringify(state),
      memoryId,
      hard,
      actor,
      nowLabel,
    ),
  ) as { state: TState; mode: string };
}

export function noemaPageIndexRust<T = unknown>(state: unknown): T {
  return JSON.parse(wasm().wasm_noema_page_index_json(JSON.stringify(state))) as T;
}

// 6. LLM-Wiki & Code Knowledge Graph
export function wikiReverseCodebaseRust<T = unknown>(
  files: Array<{ relPath: string; content: string }>,
  options: { name?: string; repoRoot?: string; nowLabel?: string; autoAcceptMemories?: boolean } = {},
  noemaState?: unknown,
): T {
  const opts = {
    name: options.name ?? "Codebase Knowledge Wiki",
    repoRoot: options.repoRoot ?? null,
    nowLabel: options.nowLabel ?? "TS-SDK",
    autoAcceptMemories: options.autoAcceptMemories ?? false,
  };
  return JSON.parse(
    wasm().wasm_wiki_reverse_codebase_json(
      JSON.stringify(files),
      JSON.stringify(opts),
      noemaState !== undefined ? JSON.stringify(noemaState) : null,
    ),
  ) as T;
}

export function wikiLintRust<T = unknown>(wiki: unknown, nowLabel = new Date().toISOString()): T {
  return JSON.parse(wasm().wasm_wiki_lint_json(JSON.stringify(wiki), nowLabel)) as T;
}

export function wikiQueryRust<T = unknown>(
  wiki: unknown,
  question: string,
  noemaState?: unknown,
  fileBack = false,
  nowLabel = new Date().toISOString(),
): T {
  return JSON.parse(
    wasm().wasm_wiki_query_json(
      JSON.stringify(wiki),
      noemaState !== undefined ? JSON.stringify(noemaState) : null,
      question,
      fileBack,
      nowLabel,
    ),
  ) as T;
}

export function wikiExtractWikilinksRust(markdown: string): string[] {
  return JSON.parse(wasm().wasm_wiki_extract_wikilinks_json(markdown)) as string[];
}

export function wikiNormalizeSlugRust(raw: string): string {
  return wasm().wasm_wiki_normalize_slug(raw);
}

export function wikiKgToMermaidRust(kg: unknown, maxNodes = 64): string {
  return wasm().wasm_wiki_kg_to_mermaid(JSON.stringify(kg), maxNodes);
}

export function wikiKgToBoardRust<T = unknown>(kg: unknown, docId = 1, maxNodes = 64): T {
  return JSON.parse(wasm().wasm_wiki_kg_to_board_json(JSON.stringify(kg), docId, maxNodes)) as T;
}

// 7. Local AI Tool Metadata & Dispatch
export function listLocalToolsRust<T = unknown[]>(): T {
  return JSON.parse(wasm().wasm_list_local_tools_json()) as T;
}

export function dispatchToolRust<T = unknown>(name: string, args: Record<string, unknown>): T {
  return JSON.parse(wasm().wasm_dispatch_tool_json(name, JSON.stringify(args))) as T;
}
