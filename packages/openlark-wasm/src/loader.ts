import initWasm, { initSync } from "../pkg/openlark_wasm.js";
import * as wasmModule from "../pkg/openlark_wasm.js";

export type WasmInitInput = ArrayBuffer | ArrayBufferView | string | object;
export type WasmSyncInitInput = ArrayBuffer | ArrayBufferView | object;

export interface OpenLarkWasmBindings {
  readonly WasmDoc: {
    new (client_id: number): {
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
    };
    restore_snapshot(client_id: number, bytes: Uint8Array | number[]): unknown;
    root_key(): string;
  };
  wasm_auto_layout_json(graph_json: string, direction: string): string;
  wasm_base_export_csv_json(snapshot_json: string, table_id: number): string;
  wasm_base_import_csv_json(csv: string, table_name: string): string;
  wasm_base_query_records_json(fields_json: string, records_json: string, opts_json: string): string;
  wasm_blocks_to_html_json(blocks_json: string): string;
  wasm_build_docx_json(blocks_json: string, title: string): Uint8Array;
  wasm_crc32(data: Uint8Array | number[]): number;
  wasm_create_zip_json(entries_json: string, deflate: boolean): Uint8Array;
  wasm_decode_client_msg_json(bytes: Uint8Array | number[]): string;
  wasm_decode_ops_json(bytes: Uint8Array | number[]): string;
  wasm_decode_server_msg_json(bytes: Uint8Array | number[]): string;
  wasm_deflate_raw(data: Uint8Array | number[]): Uint8Array;
  wasm_dispatch_tool_json(name: string, args_json: string): string;
  wasm_encode_client_msg_json(msg_json: string): Uint8Array;
  wasm_encode_ops_json(ops_json: string): Uint8Array;
  wasm_encode_server_msg_json(msg_json: string): Uint8Array;
  wasm_escape_xml(text: string): string;
  wasm_eval_sheet_json(cells_json: string): string;
  wasm_export_mindmap_to_xmind_json(topics_json: string): Uint8Array;
  wasm_export_slides_to_pptx_json(slides_json: string): Uint8Array;
  wasm_format_csv_json(rows_json: string): string;
  wasm_from_mermaid_json(mermaid: string): string;
  wasm_inflate_raw(data: Uint8Array | number[], limit: number): Uint8Array;
  wasm_is_valid_key(key: string): boolean;
  wasm_key_between(a?: string | null, b?: string | null): string;
  wasm_list_local_tools_json(): string;
  wasm_list_zip_json(zip_bytes: Uint8Array | number[]): string;
  wasm_noema_contains_secret(text: string): boolean;
  wasm_noema_distill_doc_json(
    state_json: string,
    doc_id: number,
    doc_title: string,
    markdown: string,
    actor: string,
    now_label: string,
  ): string;
  wasm_noema_forget_memory_json(
    state_json: string,
    memory_id: string,
    hard: boolean,
    actor: string,
    now_label: string,
  ): string;
  wasm_noema_fusion_recall_json(state_json: string, req_json: string): string;
  wasm_noema_new_state_json(): string;
  wasm_noema_page_index_json(state_json: string): string;
  wasm_noema_review_decide_json(
    state_json: string,
    candidate_id: string,
    action_json: string,
    actor: string,
    now_label: string,
  ): string;
  wasm_noema_submit_candidate_json(
    state_json: string,
    req_json: string,
    actor: string,
    now_label: string,
  ): string;
  wasm_op_compute_layout_json(doc_json: string, page_idx: number): string;
  wasm_op_create_starter_json(kind: string): string;
  wasm_op_export_code(doc_json: string, page_idx: number, target: string): string;
  wasm_op_extract_from_markdown_json(markdown: string): string;
  wasm_op_extract_text_index(doc_json: string): string;
  wasm_op_format_markdown_block(doc_json: string): string;
  wasm_op_generate_offline_json(
    prompt: string,
    base_doc_json: string | null | undefined,
    page_idx: number,
  ): string;
  wasm_op_lint_json(doc_json: string, page_idx: number): string;
  wasm_op_render_svg(doc_json: string, page_idx: number): string;
  wasm_op_wcag_contrast(fg_hex: string, bg_hex: string): number | undefined;
  wasm_parse_csv_json(input: string): string;
  wasm_parse_docx_json(bytes: Uint8Array | number[]): string;
  wasm_parse_html_json(html: string): string;
  wasm_parse_markdown_json(md: string): string;
  wasm_parse_pptx_to_slides_json(bytes: Uint8Array | number[]): string;
  wasm_parse_xmind_to_mindmap_json(bytes: Uint8Array | number[]): string;
  wasm_parse_xml_json(xml: string): string;
  wasm_read_xlsx_json(bytes: Uint8Array | number[]): string;
  wasm_read_zip_entry(zip_bytes: Uint8Array | number[], name: string): Uint8Array;
  wasm_render_board_svg_json(graph_json: string): string;
  wasm_render_slide_svg_json(slide_json: string): string;
  wasm_to_markdown_json(blocks_json: string): string;
  wasm_to_mermaid_json(graph_json: string): string;
  wasm_wiki_extract_wikilinks_json(markdown: string): string;
  wasm_wiki_kg_to_board_json(kg_json: string, doc_id: number, max_nodes: number): string;
  wasm_wiki_kg_to_mermaid(kg_json: string, max_nodes: number): string;
  wasm_wiki_lint_json(wiki_json: string, now_label: string): string;
  wasm_wiki_normalize_slug(raw: string): string;
  wasm_wiki_query_json(
    wiki_json: string,
    noema_json: string | null | undefined,
    question: string,
    file_back: boolean,
    now_label: string,
  ): string;
  wasm_wiki_reverse_codebase_json(
    files_json: string,
    opts_json: string,
    noema_json?: string | null,
  ): string;
  wasm_write_xlsx_json(workbook_json: string): Uint8Array;
}

const rawBindings = wasmModule as unknown as OpenLarkWasmBindings;

let initialized = false;
let initPromise: Promise<void> | null = null;

export function isWasmReady(): boolean {
  return initialized;
}

export function initOpenLarkWasmSync(moduleOrBytes?: WasmSyncInitInput): OpenLarkWasmBindings {
  if (!initialized) {
    if (moduleOrBytes) {
      initSync({ module: moduleOrBytes as Parameters<typeof initSync>[0] });
      initialized = true;
    } else {
      tryAutoInitNodeSync();
    }
  }
  if (!initialized) {
    throw new Error(
      "@zseven-w/openlark-wasm is not initialized in browser/worker; call `await initOpenLarkWasm()` first or pass WASM bytes to `initOpenLarkWasmSync(bytes)`.",
    );
  }
  return rawBindings;
}

export async function initOpenLarkWasm(
  input?: WasmInitInput | Promise<WasmInitInput>,
): Promise<OpenLarkWasmBindings> {
  if (initialized) return rawBindings;
  if (!initPromise) {
    initPromise = (async () => {
      if (!input && tryAutoInitNodeSync()) {
        return;
      }
      if (input !== undefined) {
        await initWasm({ module_or_path: input as Parameters<typeof initWasm>[0] });
      } else {
        await initWasm();
      }
      initialized = true;
    })();
  }
  await initPromise;
  return rawBindings;
}

export function tryAutoInitNodeSync(): boolean {
  if (initialized) return true;
  const g = globalThis as {
    process?: {
      versions?: { node?: string };
      getBuiltinModule?: (id: string) =>
        | {
            readFileSync?: (path: string) => Uint8Array;
            fileURLToPath?: (url: string) => string;
          }
        | undefined;
    };
  };
  if (!g.process?.versions?.node) return false;
  try {
    const fsMod = g.process.getBuiltinModule?.("node:fs");
    const urlMod = g.process.getBuiltinModule?.("node:url");
    if (!fsMod?.readFileSync || !urlMod?.fileURLToPath) return false;
    const metaUrl = (import.meta as { url?: string }).url;
    if (!metaUrl) return false;
    const here = urlMod.fileURLToPath(metaUrl).replace(/\\/g, "/");
    const pkgDir = here.replace(/\/(?:src|dist)\/loader\.[jt]s$/, "/pkg");
    const bytes = fsMod.readFileSync(`${pkgDir}/openlark_wasm_bg.wasm`);
    initSync({ module: bytes });
    initialized = true;
    return true;
  } catch {
    return false;
  }
}

export function wasm(): OpenLarkWasmBindings {
  if (!initialized) {
    return initOpenLarkWasmSync();
  }
  return rawBindings;
}

tryAutoInitNodeSync();
