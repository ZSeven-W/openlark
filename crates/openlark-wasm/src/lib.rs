//! Pure-Rust WebAssembly bindings backing the `@zseven-w/*` TypeScript SDK suite.
//!
//! All domain logic lives in `openlark-ooxml`, `openlark-collab`, and `openlark-core`.
//! Inner helper functions return `Result<_, String>` so they can be unit-tested on native
//! targets via `cargo test -p openlark-wasm`, while thin `#[wasm_bindgen]` wrappers adapt
//! errors to `JsValue` for browser and Node.js consumers.

use std::collections::BTreeMap;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use openlark_collab::{
    decode_client_msg, decode_ops, decode_server_msg, encode_client_msg, encode_ops,
    encode_server_msg, id_key, is_valid_key, key_between, parse_key, ClientMessage, Doc, Op,
    ServerMessage, SnapshotPayload, SyncMode, ROOT,
};
use openlark_core::base_engine::{
    export_base_to_csv, import_csv_to_base, query_records, BaseField, BaseRichRecord,
    BaseSnapshot, QueryRecordsOptions,
};
use openlark_core::formula::{FormulaEngine, FormulaValue};
use openlark_core::llm_wiki::{
    extract_wikilinks, normalize_slug, reverse_engineer_codebase, CodeKnowledgeGraph,
    CodebaseFileInput, LlmWiki, ReverseCodebaseOptions,
};
use openlark_core::noema::{
    contains_secret_material, distill_doc_to_candidates, forget_memory, fusion_recall,
    review_decide, submit_candidate, NoemaMemoryState, NoemaPageIndex, NoemaRecallRequest,
    NoemaRememberRequest, NoemaReviewAction,
};
use openlark_core::openpencil::{
    compute_scene_rects, create_starter_op_doc, export_op_code, extract_design_refs_from_markdown,
    extract_op_text_index, extract_openpencil_blocks_from_markdown,
    format_openpencil_markdown_block, generate_op_design_offline, lint_op_document,
    render_op_to_svg, wcag_contrast_ratio, OpCodeTarget, OpDocument, OpTemplateKind,
};
use openlark_core::sdk::list_local_tools;
use openlark_ooxml::board::{
    auto_layout, export_mindmap_to_xmind, from_mermaid, parse_xmind_to_mindmap, render_board_svg,
    to_mermaid, BoardSvgOptions, FlowDirection, FlowGraph, FromMermaidOptions, MindTopic,
    XmindImportOptions,
};
use openlark_ooxml::csv::{format_csv, parse_csv};
use openlark_ooxml::docx::{
    build_docx_with_options, parse_docx, DocxExportOptions, DOCX_MAX_BYTES,
};
use openlark_ooxml::markdown::{blocks_to_html, parse_html, parse_markdown, to_markdown, MdBlock};
use openlark_ooxml::pptx::{
    export_slides_to_pptx, parse_pptx_to_slides, render_slide_svg, PptxSlide, SlideSvgOptions,
};
use openlark_ooxml::xlsx::{read_xlsx, write_xlsx, XlsxWorkbook};
use openlark_ooxml::xml::{escape_xml, parse_xml, XmlElement, XmlNode};
use openlark_ooxml::zip::{
    crc32, create_zip_with_options, deflate_raw, inflate_raw, list_zip, read_zip_entry,
    CompressionMode, ZipCreateOptions, ZipEntryInput,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

fn js_err(msg: impl Into<String>) -> JsValue {
    JsValue::from_str(&msg.into())
}

fn serialize_json<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|e| format!("JSON serialize error: {e}"))
}

// ---------------------------------------------------------------------------
// DTOs for non-serde wire/XML types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZipInputDto {
    name: String,
    data_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZipEntryDto {
    name: String,
    method: u16,
    flags: u16,
    crc: u32,
    compressed_size: u32,
    size: u32,
    local_offset: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct XmlElementDto {
    name: String,
    attrs: BTreeMap<String, String>,
    children: Vec<XmlNodeDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum XmlNodeDto {
    Element { element: XmlElementDto },
    Text { text: String },
}

fn xml_to_dto(el: &XmlElement) -> XmlElementDto {
    XmlElementDto {
        name: el.name.clone(),
        attrs: el.attrs.clone(),
        children: el
            .children
            .iter()
            .map(|c| match c {
                XmlNode::Element(child) => XmlNodeDto::Element {
                    element: xml_to_dto(child),
                },
                XmlNode::Text(t) => XmlNodeDto::Text { text: t.clone() },
            })
            .collect(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ClientMsgDto {
    #[serde(rename_all = "camelCase")]
    Hello {
        doc_id: u64,
        client_id: u64,
        last_seq: u64,
        #[serde(default)]
        history_epoch: Option<u64>,
    },
    #[serde(rename_all = "camelCase")]
    Ops { batch_base64: String },
    #[serde(rename_all = "camelCase")]
    Ack { seq: u64 },
    #[serde(rename_all = "camelCase")]
    Aware { state: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ServerMsgDto {
    #[serde(rename_all = "camelCase")]
    Welcome {
        client_id: u64,
        head_seq: u64,
        #[serde(default)]
        snapshot: Option<SnapshotDto>,
        #[serde(default)]
        history_epoch: Option<u64>,
        #[serde(default)]
        mode: Option<SyncMode>,
    },
    #[serde(rename_all = "camelCase")]
    Projection {
        head_seq: u64,
        history_epoch: u64,
        state_base64: String,
    },
    #[serde(rename_all = "camelCase")]
    Ops {
        first_seq: u64,
        batch_base64: String,
    },
    #[serde(rename_all = "camelCase")]
    Ack { first_seq: u64, count: u64 },
    #[serde(rename_all = "camelCase")]
    Aware { client_id: u64, state: String },
    #[serde(rename_all = "camelCase")]
    Error { code: String, message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotDto {
    seq: u64,
    state_base64: String,
}

// ---------------------------------------------------------------------------
// 1. OOXML / ZIP / XML / CSV / Markdown / DOCX / XLSX / PPTX / Board
// ---------------------------------------------------------------------------

pub fn inner_create_zip_json(entries_json: &str, deflate: bool) -> Result<Vec<u8>, String> {
    let inputs: Vec<ZipInputDto> =
        serde_json::from_str(entries_json).map_err(|e| format!("invalid entries JSON: {e}"))?;
    let mut prepared = Vec::with_capacity(inputs.len());
    for entry in inputs {
        let data = B64
            .decode(entry.data_base64.as_bytes())
            .map_err(|e| format!("invalid base64 for `{}`: {e}", entry.name))?;
        prepared.push(ZipEntryInput::new(entry.name, data));
    }
    let opts = ZipCreateOptions {
        compression: if deflate {
            CompressionMode::Deflate
        } else {
            CompressionMode::Store
        },
        ..Default::default()
    };
    create_zip_with_options(&prepared, opts).map_err(|e| e.to_string())
}

pub fn inner_list_zip_json(zip_bytes: &[u8]) -> Result<String, String> {
    let entries = list_zip(zip_bytes).map_err(|e| e.to_string())?;
    let dtos: Vec<ZipEntryDto> = entries
        .into_iter()
        .map(|e| ZipEntryDto {
            name: e.name,
            method: e.method,
            flags: e.flags,
            crc: e.crc,
            compressed_size: e.compressed_size,
            size: e.size,
            local_offset: e.local_offset,
        })
        .collect();
    serialize_json(&dtos)
}

pub fn inner_read_zip_entry(zip_bytes: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let entries = list_zip(zip_bytes).map_err(|e| e.to_string())?;
    let entry = entries
        .into_iter()
        .find(|e| e.name == name)
        .ok_or_else(|| format!("ZIP entry `{name}` not found"))?;
    read_zip_entry(zip_bytes, &entry, DOCX_MAX_BYTES * 2).map_err(|e| e.to_string())
}

pub fn inner_parse_xml_json(xml: &str) -> Result<String, String> {
    let el = parse_xml(xml).map_err(|e| e.to_string())?;
    serialize_json(&xml_to_dto(&el))
}

pub fn inner_build_docx_json(blocks_json: &str, title: &str) -> Result<Vec<u8>, String> {
    let blocks: Vec<MdBlock> =
        serde_json::from_str(blocks_json).map_err(|e| format!("invalid blocks JSON: {e}"))?;
    let mut opts = DocxExportOptions::default();
    if !title.is_empty() {
        opts.title = Some(title.to_string());
    }
    build_docx_with_options(&blocks, &opts).map_err(|e| e.to_string())
}

pub fn inner_parse_docx_json(bytes: &[u8]) -> Result<String, String> {
    let res = parse_docx(bytes).map_err(|e| e.to_string())?;
    serialize_json(&json!({
        "blocks": res.blocks,
        "title": res.title,
        "warnings": res.warnings,
        "comments": res.comments,
        "footnotes": res.footnotes,
        "headerText": res.header_text,
        "footerText": res.footer_text,
    }))
}

pub fn inner_write_xlsx_json(workbook_json: &str) -> Result<Vec<u8>, String> {
    let wb: XlsxWorkbook = serde_json::from_str(workbook_json)
        .map_err(|e| format!("invalid XlsxWorkbook JSON: {e}"))?;
    write_xlsx(&wb).map_err(|e| e.to_string())
}

pub fn inner_read_xlsx_json(bytes: &[u8]) -> Result<String, String> {
    let res = read_xlsx(bytes).map_err(|e| e.to_string())?;
    serialize_json(&json!({
        "workbook": res.workbook,
        "warnings": res.warnings,
    }))
}

pub fn inner_export_slides_pptx_json(slides_json: &str) -> Result<Vec<u8>, String> {
    let slides: Vec<PptxSlide> =
        serde_json::from_str(slides_json).map_err(|e| format!("invalid PptxSlide[] JSON: {e}"))?;
    export_slides_to_pptx(&slides).map_err(|e| e.to_string())
}

pub fn inner_parse_pptx_json(bytes: &[u8]) -> Result<String, String> {
    let res = parse_pptx_to_slides(bytes).map_err(|e| e.to_string())?;
    serialize_json(&json!({
        "pages": res.pages,
        "shapeCount": res.shape_count,
        "warnings": res.warnings,
    }))
}

pub fn inner_render_slide_svg_json(slide_json: &str) -> Result<String, String> {
    let slide: PptxSlide =
        serde_json::from_str(slide_json).map_err(|e| format!("invalid PptxSlide JSON: {e}"))?;
    Ok(render_slide_svg(&slide, &SlideSvgOptions::default()))
}

pub fn inner_from_mermaid_json(mermaid: &str) -> Result<String, String> {
    let graph = from_mermaid(mermaid, &FromMermaidOptions::default());
    serialize_json(&graph)
}

pub fn inner_to_mermaid_json(graph_json: &str) -> Result<String, String> {
    let graph: FlowGraph =
        serde_json::from_str(graph_json).map_err(|e| format!("invalid FlowGraph JSON: {e}"))?;
    Ok(to_mermaid(&graph))
}

pub fn inner_auto_layout_json(graph_json: &str, direction: &str) -> Result<String, String> {
    let graph: FlowGraph =
        serde_json::from_str(graph_json).map_err(|e| format!("invalid FlowGraph JSON: {e}"))?;
    let dir = match direction.trim().to_ascii_uppercase().as_str() {
        "LR" => FlowDirection::Lr,
        _ => FlowDirection::Td,
    };
    serialize_json(&auto_layout(graph, dir))
}

pub fn inner_render_board_svg_json(graph_json: &str) -> Result<String, String> {
    let graph: FlowGraph =
        serde_json::from_str(graph_json).map_err(|e| format!("invalid FlowGraph JSON: {e}"))?;
    Ok(render_board_svg(&graph, &BoardSvgOptions::default()))
}

pub fn inner_export_xmind_json(topics_json: &str) -> Result<Vec<u8>, String> {
    let mind: Vec<MindTopic> =
        serde_json::from_str(topics_json).map_err(|e| format!("invalid MindTopic[] JSON: {e}"))?;
    let graph = FlowGraph {
        mind,
        ..Default::default()
    };
    export_mindmap_to_xmind(&graph).map_err(|e| e.to_string())
}

pub fn inner_parse_xmind_json(bytes: &[u8]) -> Result<String, String> {
    let res = parse_xmind_to_mindmap(bytes, &XmindImportOptions::default())
        .map_err(|e| e.to_string())?;
    serialize_json(&json!({
        "mind": res.mind,
        "mindCollapsed": res.mind_collapsed,
        "mindStyles": res.mind_styles,
        "mindPaints": res.mind_paints,
        "mindTextFormats": res.mind_text_formats,
        "mindDescriptions": res.mind_descriptions,
        "topicCount": res.topic_count,
        "sheetCount": res.sheet_count,
        "warnings": res.warnings,
    }))
}

#[wasm_bindgen]
pub fn wasm_crc32(data: &[u8]) -> u32 {
    crc32(data)
}

#[wasm_bindgen]
pub fn wasm_deflate_raw(data: &[u8]) -> Result<Vec<u8>, JsValue> {
    deflate_raw(data).map_err(|e| js_err(e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_inflate_raw(data: &[u8], limit: usize) -> Result<Vec<u8>, JsValue> {
    let cap = if limit == 0 {
        DOCX_MAX_BYTES * 2
    } else {
        limit
    };
    inflate_raw(data, cap).map_err(|e| js_err(e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_create_zip_json(entries_json: &str, deflate: bool) -> Result<Vec<u8>, JsValue> {
    inner_create_zip_json(entries_json, deflate).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_list_zip_json(zip_bytes: &[u8]) -> Result<String, JsValue> {
    inner_list_zip_json(zip_bytes).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_read_zip_entry(zip_bytes: &[u8], name: &str) -> Result<Vec<u8>, JsValue> {
    inner_read_zip_entry(zip_bytes, name).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_escape_xml(text: &str) -> String {
    escape_xml(text)
}

#[wasm_bindgen]
pub fn wasm_parse_xml_json(xml: &str) -> Result<String, JsValue> {
    inner_parse_xml_json(xml).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_parse_csv_json(input: &str) -> Result<String, JsValue> {
    serialize_json(&parse_csv(input)).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_format_csv_json(rows_json: &str) -> Result<String, JsValue> {
    let rows: Vec<Vec<String>> =
        serde_json::from_str(rows_json).map_err(|e| js_err(format!("invalid rows JSON: {e}")))?;
    Ok(format_csv(&rows))
}

#[wasm_bindgen]
pub fn wasm_parse_markdown_json(md: &str) -> Result<String, JsValue> {
    serialize_json(&parse_markdown(md)).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_to_markdown_json(blocks_json: &str) -> Result<String, JsValue> {
    let blocks: Vec<MdBlock> =
        serde_json::from_str(blocks_json).map_err(|e| js_err(format!("invalid blocks JSON: {e}")))?;
    Ok(to_markdown(&blocks))
}

#[wasm_bindgen]
pub fn wasm_parse_html_json(html: &str) -> Result<String, JsValue> {
    serialize_json(&parse_html(html)).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_blocks_to_html_json(blocks_json: &str) -> Result<String, JsValue> {
    let blocks: Vec<MdBlock> =
        serde_json::from_str(blocks_json).map_err(|e| js_err(format!("invalid blocks JSON: {e}")))?;
    Ok(blocks_to_html(&blocks))
}

#[wasm_bindgen]
pub fn wasm_build_docx_json(blocks_json: &str, title: &str) -> Result<Vec<u8>, JsValue> {
    inner_build_docx_json(blocks_json, title).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_parse_docx_json(bytes: &[u8]) -> Result<String, JsValue> {
    inner_parse_docx_json(bytes).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_write_xlsx_json(workbook_json: &str) -> Result<Vec<u8>, JsValue> {
    inner_write_xlsx_json(workbook_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_read_xlsx_json(bytes: &[u8]) -> Result<String, JsValue> {
    inner_read_xlsx_json(bytes).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_export_slides_to_pptx_json(slides_json: &str) -> Result<Vec<u8>, JsValue> {
    inner_export_slides_pptx_json(slides_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_parse_pptx_to_slides_json(bytes: &[u8]) -> Result<String, JsValue> {
    inner_parse_pptx_json(bytes).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_render_slide_svg_json(slide_json: &str) -> Result<String, JsValue> {
    inner_render_slide_svg_json(slide_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_from_mermaid_json(mermaid: &str) -> Result<String, JsValue> {
    inner_from_mermaid_json(mermaid).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_to_mermaid_json(graph_json: &str) -> Result<String, JsValue> {
    inner_to_mermaid_json(graph_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_auto_layout_json(graph_json: &str, direction: &str) -> Result<String, JsValue> {
    inner_auto_layout_json(graph_json, direction).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_render_board_svg_json(graph_json: &str) -> Result<String, JsValue> {
    inner_render_board_svg_json(graph_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_export_mindmap_to_xmind_json(topics_json: &str) -> Result<Vec<u8>, JsValue> {
    inner_export_xmind_json(topics_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_parse_xmind_to_mindmap_json(bytes: &[u8]) -> Result<String, JsValue> {
    inner_parse_xmind_json(bytes).map_err(js_err)
}

// ---------------------------------------------------------------------------
// 2. Collab CRDT + Binary Wire Protocol
// ---------------------------------------------------------------------------

#[wasm_bindgen]
pub struct WasmDoc {
    inner: Doc,
}

#[wasm_bindgen]
impl WasmDoc {
    #[wasm_bindgen(constructor)]
    pub fn new(client_id: u32) -> Result<WasmDoc, JsValue> {
        Doc::new(u64::from(client_id))
            .map(|inner| Self { inner })
            .map_err(|e| js_err(e.to_string()))
    }

    pub fn root_key() -> String {
        id_key(ROOT)
    }

    pub fn create_block(
        &mut self,
        block_type: &str,
        parent_key: &str,
        index: usize,
    ) -> Result<String, JsValue> {
        let parent =
            parse_key(parent_key).ok_or_else(|| js_err(format!("invalid parent key: {parent_key}")))?;
        let op = self
            .inner
            .create_block(block_type, parent, index)
            .map_err(|e| js_err(e.to_string()))?;
        let key = match op {
            Op::BCreate { id, .. } => id_key(id),
            _ => String::new(),
        };
        serialize_json(&json!({ "key": key, "op": op })).map_err(js_err)
    }

    pub fn insert_text(
        &mut self,
        block_key: &str,
        offset: usize,
        text: &str,
    ) -> Result<String, JsValue> {
        let block =
            parse_key(block_key).ok_or_else(|| js_err(format!("invalid block key: {block_key}")))?;
        let ops = self
            .inner
            .insert_text(block, offset, text)
            .map_err(|e| js_err(e.to_string()))?;
        serialize_json(&ops).map_err(js_err)
    }

    pub fn delete_text(
        &mut self,
        block_key: &str,
        offset: usize,
        len: usize,
    ) -> Result<String, JsValue> {
        let block =
            parse_key(block_key).ok_or_else(|| js_err(format!("invalid block key: {block_key}")))?;
        let ops = self
            .inner
            .delete_text(block, offset, len)
            .map_err(|e| js_err(e.to_string()))?;
        serialize_json(&ops).map_err(js_err)
    }

    pub fn set_prop(&mut self, block_key: &str, key: &str, value: &str) -> Result<String, JsValue> {
        let block =
            parse_key(block_key).ok_or_else(|| js_err(format!("invalid block key: {block_key}")))?;
        let op = self
            .inner
            .set_prop(block, key, value)
            .map_err(|e| js_err(e.to_string()))?;
        serialize_json(&op).map_err(js_err)
    }

    pub fn delete_block(&mut self, block_key: &str) -> Result<String, JsValue> {
        let block =
            parse_key(block_key).ok_or_else(|| js_err(format!("invalid block key: {block_key}")))?;
        let op = self
            .inner
            .delete_block(block)
            .map_err(|e| js_err(e.to_string()))?;
        serialize_json(&op).map_err(js_err)
    }

    pub fn text(&mut self, block_key: &str) -> Result<String, JsValue> {
        let block =
            parse_key(block_key).ok_or_else(|| js_err(format!("invalid block key: {block_key}")))?;
        self.inner.text(block).map_err(|e| js_err(e.to_string()))
    }

    pub fn view_json(&mut self) -> Result<String, JsValue> {
        let view = self.inner.view();
        serialize_json(&view).map_err(js_err)
    }

    pub fn encode_snapshot(&mut self) -> Result<Vec<u8>, JsValue> {
        self.inner.encode_state().map_err(|e| js_err(e.to_string()))
    }

    pub fn restore_snapshot(client_id: u32, bytes: &[u8]) -> Result<WasmDoc, JsValue> {
        Doc::from_state(u64::from(client_id), bytes)
            .map(|inner| Self { inner })
            .map_err(|e| js_err(e.to_string()))
    }

    pub fn apply_ops_bytes(&mut self, bytes: &[u8]) -> Result<usize, JsValue> {
        let ops = decode_ops(bytes).map_err(|e| js_err(e.to_string()))?;
        let mut applied = 0usize;
        for op in ops {
            if self.inner.apply(op).map_err(|e| js_err(e.to_string()))? {
                applied += 1;
            }
        }
        Ok(applied)
    }
}

pub fn inner_encode_ops_json(ops_json: &str) -> Result<Vec<u8>, String> {
    let ops: Vec<Op> =
        serde_json::from_str(ops_json).map_err(|e| format!("invalid Op[] JSON: {e}"))?;
    encode_ops(&ops).map_err(|e| e.to_string())
}

pub fn inner_decode_ops_json(bytes: &[u8]) -> Result<String, String> {
    let ops = decode_ops(bytes).map_err(|e| e.to_string())?;
    serialize_json(&ops)
}

pub fn inner_encode_client_msg_json(msg_json: &str) -> Result<Vec<u8>, String> {
    let dto: ClientMsgDto =
        serde_json::from_str(msg_json).map_err(|e| format!("invalid ClientMsg JSON: {e}"))?;
    let wire = match dto {
        ClientMsgDto::Hello {
            doc_id,
            client_id,
            last_seq,
            history_epoch,
        } => ClientMessage::Hello {
            doc_id,
            client_id,
            last_seq,
            history_epoch,
        },
        ClientMsgDto::Ops { batch_base64 } => ClientMessage::Ops {
            batch: B64
                .decode(batch_base64.as_bytes())
                .map_err(|e| format!("invalid ops batch base64: {e}"))?,
        },
        ClientMsgDto::Ack { seq } => ClientMessage::Ack { seq },
        ClientMsgDto::Aware { state } => ClientMessage::Aware { state },
    };
    encode_client_msg(&wire).map_err(|e| e.to_string())
}

pub fn inner_decode_client_msg_json(bytes: &[u8]) -> Result<String, String> {
    let wire = decode_client_msg(bytes).map_err(|e| e.to_string())?;
    let dto = match wire {
        ClientMessage::Hello {
            doc_id,
            client_id,
            last_seq,
            history_epoch,
        } => ClientMsgDto::Hello {
            doc_id,
            client_id,
            last_seq,
            history_epoch,
        },
        ClientMessage::Ops { batch } => ClientMsgDto::Ops {
            batch_base64: B64.encode(batch),
        },
        ClientMessage::Ack { seq } => ClientMsgDto::Ack { seq },
        ClientMessage::Aware { state } => ClientMsgDto::Aware { state },
    };
    serialize_json(&dto)
}

pub fn inner_encode_server_msg_json(msg_json: &str) -> Result<Vec<u8>, String> {
    let dto: ServerMsgDto =
        serde_json::from_str(msg_json).map_err(|e| format!("invalid ServerMsg JSON: {e}"))?;
    let wire = match dto {
        ServerMsgDto::Welcome {
            client_id,
            head_seq,
            snapshot,
            history_epoch,
            mode,
        } => ServerMessage::Welcome {
            client_id,
            head_seq,
            snapshot: match snapshot {
                Some(s) => Some(SnapshotPayload {
                    seq: s.seq,
                    state: B64
                        .decode(s.state_base64.as_bytes())
                        .map_err(|e| format!("invalid snapshot base64: {e}"))?,
                }),
                None => None,
            },
            history_epoch,
            mode,
        },
        ServerMsgDto::Projection {
            head_seq,
            history_epoch,
            state_base64,
        } => ServerMessage::Projection {
            head_seq,
            history_epoch,
            state: B64
                .decode(state_base64.as_bytes())
                .map_err(|e| format!("invalid projection base64: {e}"))?,
        },
        ServerMsgDto::Ops {
            first_seq,
            batch_base64,
        } => ServerMessage::SOps {
            first_seq,
            batch: B64
                .decode(batch_base64.as_bytes())
                .map_err(|e| format!("invalid sops base64: {e}"))?,
        },
        ServerMsgDto::Ack { first_seq, count } => ServerMessage::SAck { first_seq, count },
        ServerMsgDto::Aware { client_id, state } => ServerMessage::SAware { client_id, state },
        ServerMsgDto::Error { code, message } => ServerMessage::Error { code, message },
    };
    encode_server_msg(&wire).map_err(|e| e.to_string())
}

pub fn inner_decode_server_msg_json(bytes: &[u8]) -> Result<String, String> {
    let wire = decode_server_msg(bytes).map_err(|e| e.to_string())?;
    let dto = match wire {
        ServerMessage::Welcome {
            client_id,
            head_seq,
            snapshot,
            history_epoch,
            mode,
        } => ServerMsgDto::Welcome {
            client_id,
            head_seq,
            snapshot: snapshot.map(|s| SnapshotDto {
                seq: s.seq,
                state_base64: B64.encode(s.state),
            }),
            history_epoch,
            mode,
        },
        ServerMessage::Projection {
            head_seq,
            history_epoch,
            state,
        } => ServerMsgDto::Projection {
            head_seq,
            history_epoch,
            state_base64: B64.encode(state),
        },
        ServerMessage::SOps { first_seq, batch } => ServerMsgDto::Ops {
            first_seq,
            batch_base64: B64.encode(batch),
        },
        ServerMessage::SAck { first_seq, count } => ServerMsgDto::Ack { first_seq, count },
        ServerMessage::SAware { client_id, state } => ServerMsgDto::Aware { client_id, state },
        ServerMessage::Error { code, message } => ServerMsgDto::Error { code, message },
    };
    serialize_json(&dto)
}

#[wasm_bindgen]
pub fn wasm_encode_ops_json(ops_json: &str) -> Result<Vec<u8>, JsValue> {
    inner_encode_ops_json(ops_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_decode_ops_json(bytes: &[u8]) -> Result<String, JsValue> {
    inner_decode_ops_json(bytes).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_encode_client_msg_json(msg_json: &str) -> Result<Vec<u8>, JsValue> {
    inner_encode_client_msg_json(msg_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_decode_client_msg_json(bytes: &[u8]) -> Result<String, JsValue> {
    inner_decode_client_msg_json(bytes).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_encode_server_msg_json(msg_json: &str) -> Result<Vec<u8>, JsValue> {
    inner_encode_server_msg_json(msg_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_decode_server_msg_json(bytes: &[u8]) -> Result<String, JsValue> {
    inner_decode_server_msg_json(bytes).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_key_between(a: Option<String>, b: Option<String>) -> Result<String, JsValue> {
    key_between(a.as_deref().unwrap_or(""), b.as_deref().unwrap_or(""))
        .map_err(|e| js_err(e.to_string()))
}

#[wasm_bindgen]
pub fn wasm_is_valid_key(key: &str) -> bool {
    is_valid_key(key)
}

// ---------------------------------------------------------------------------
// 3. Formula Engine & Base Engine (`openlark-core`)
// ---------------------------------------------------------------------------

fn formula_value_to_json(v: &FormulaValue) -> Value {
    match v {
        FormulaValue::Empty => Value::Null,
        FormulaValue::Number(n) => json!(n),
        FormulaValue::Text(s) => Value::String(s.clone()),
        FormulaValue::Bool(b) => Value::Bool(*b),
        FormulaValue::Error(e) => Value::String(e.as_str().to_string()),
        FormulaValue::Array(rows) => Value::Array(
            rows.iter()
                .map(|r| Value::Array(r.iter().map(formula_value_to_json).collect()))
                .collect(),
        ),
        FormulaValue::Lambda(_) => Value::String("#LAMBDA".to_string()),
    }
}

pub fn inner_eval_sheet_json(cells_json: &str) -> Result<String, String> {
    let raw_map: BTreeMap<String, String> =
        serde_json::from_str(cells_json).map_err(|e| format!("invalid cells JSON: {e}"))?;
    let mut engine = FormulaEngine::new();
    let sheet = "Sheet1";
    engine.ensure_sheet(sheet);
    let mut coords = Vec::new();
    for (key, raw) in &raw_map {
        let Some((r_str, c_str)) = key.split_once(':') else {
            continue;
        };
        let (Ok(row), Ok(col)) = (r_str.parse::<usize>(), c_str.parse::<usize>()) else {
            continue;
        };
        engine.set_cell(sheet, row, col, raw.clone());
        coords.push((key.clone(), row, col));
    }
    engine.recalculate_all();
    let mut out = serde_json::Map::new();
    for (key, row, col) in coords {
        let val = engine.get_value(sheet, row, col);
        out.insert(key, formula_value_to_json(val));
    }
    serialize_json(&Value::Object(out))
}

pub fn inner_base_query_records_json(
    fields_json: &str,
    records_json: &str,
    opts_json: &str,
) -> Result<String, String> {
    let fields: Vec<BaseField> =
        serde_json::from_str(fields_json).map_err(|e| format!("invalid BaseField[] JSON: {e}"))?;
    let records: Vec<BaseRichRecord> = serde_json::from_str(records_json)
        .map_err(|e| format!("invalid BaseRichRecord[] JSON: {e}"))?;
    let opts: QueryRecordsOptions = serde_json::from_str(opts_json)
        .map_err(|e| format!("invalid QueryRecordsOptions JSON: {e}"))?;
    let res = query_records(&records, &fields, &opts);
    serialize_json(&res)
}

pub fn inner_base_import_csv_json(csv: &str, table_name: &str) -> Result<String, String> {
    let snap = import_csv_to_base(table_name, csv)?;
    serialize_json(&snap)
}

pub fn inner_base_export_csv_json(snapshot_json: &str, table_id: u64) -> Result<String, String> {
    let snap: BaseSnapshot = serde_json::from_str(snapshot_json)
        .map_err(|e| format!("invalid BaseSnapshot JSON: {e}"))?;
    Ok(export_base_to_csv(&snap, table_id))
}

#[wasm_bindgen]
pub fn wasm_eval_sheet_json(cells_json: &str) -> Result<String, JsValue> {
    inner_eval_sheet_json(cells_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_base_query_records_json(
    fields_json: &str,
    records_json: &str,
    opts_json: &str,
) -> Result<String, JsValue> {
    inner_base_query_records_json(fields_json, records_json, opts_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_base_import_csv_json(csv: &str, table_name: &str) -> Result<String, JsValue> {
    inner_base_import_csv_json(csv, table_name).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_base_export_csv_json(snapshot_json: &str, table_id: f64) -> Result<String, JsValue> {
    inner_base_export_csv_json(snapshot_json, table_id as u64).map_err(js_err)
}

// ---------------------------------------------------------------------------
// 4. OpenPencil Engine (`openlark_core::openpencil`)
// ---------------------------------------------------------------------------

pub fn inner_op_create_starter_json(kind: &str) -> Result<String, String> {
    let tpl = OpTemplateKind::from_str_loose(kind)
        .ok_or_else(|| format!("unknown OpenPencil template kind: `{kind}`"))?;
    let doc = create_starter_op_doc(tpl);
    serialize_json(&doc)
}

pub fn inner_op_compute_layout_json(doc_json: &str, page_idx: usize) -> Result<String, String> {
    let doc: OpDocument =
        serde_json::from_str(doc_json).map_err(|e| format!("invalid OpDocument JSON: {e}"))?;
    let rects = compute_scene_rects(&doc, page_idx);
    serialize_json(&rects)
}

pub fn inner_op_render_svg(doc_json: &str, page_idx: usize) -> Result<String, String> {
    let doc: OpDocument =
        serde_json::from_str(doc_json).map_err(|e| format!("invalid OpDocument JSON: {e}"))?;
    Ok(render_op_to_svg(&doc, page_idx))
}

pub fn inner_op_export_code(
    doc_json: &str,
    page_idx: usize,
    target: &str,
) -> Result<String, String> {
    let doc: OpDocument =
        serde_json::from_str(doc_json).map_err(|e| format!("invalid OpDocument JSON: {e}"))?;
    let tgt = OpCodeTarget::from_str_loose(target)
        .ok_or_else(|| format!("unknown OpenPencil code target: `{target}`"))?;
    Ok(export_op_code(&doc, page_idx, tgt))
}

pub fn inner_op_lint_json(doc_json: &str, page_idx: usize) -> Result<String, String> {
    let doc: OpDocument =
        serde_json::from_str(doc_json).map_err(|e| format!("invalid OpDocument JSON: {e}"))?;
    let issues = lint_op_document(&doc, page_idx);
    serialize_json(&issues)
}

pub fn inner_op_generate_offline_json(
    prompt: &str,
    base_doc_json: Option<&str>,
    page_idx: usize,
) -> Result<String, String> {
    let base: Option<OpDocument> = match base_doc_json {
        Some(raw) if !raw.trim().is_empty() => Some(
            serde_json::from_str(raw).map_err(|e| format!("invalid base OpDocument JSON: {e}"))?,
        ),
        _ => None,
    };
    let (doc, summary) = generate_op_design_offline(base.as_ref(), prompt, page_idx);
    serialize_json(&json!({ "doc": doc, "summary": summary }))
}

pub fn inner_op_extract_text_index(doc_json: &str) -> Result<String, String> {
    let doc: OpDocument =
        serde_json::from_str(doc_json).map_err(|e| format!("invalid OpDocument JSON: {e}"))?;
    Ok(extract_op_text_index(&doc))
}

pub fn inner_op_format_markdown_block(doc_json: &str) -> Result<String, String> {
    let doc: OpDocument =
        serde_json::from_str(doc_json).map_err(|e| format!("invalid OpDocument JSON: {e}"))?;
    format_openpencil_markdown_block(&doc)
}

pub fn inner_op_extract_from_markdown_json(markdown: &str) -> Result<String, String> {
    let docs = extract_openpencil_blocks_from_markdown(markdown);
    let refs = extract_design_refs_from_markdown(markdown);
    serialize_json(&json!({ "docs": docs, "designRefs": refs }))
}

#[wasm_bindgen]
pub fn wasm_op_create_starter_json(kind: &str) -> Result<String, JsValue> {
    inner_op_create_starter_json(kind).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_op_compute_layout_json(doc_json: &str, page_idx: usize) -> Result<String, JsValue> {
    inner_op_compute_layout_json(doc_json, page_idx).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_op_render_svg(doc_json: &str, page_idx: usize) -> Result<String, JsValue> {
    inner_op_render_svg(doc_json, page_idx).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_op_export_code(
    doc_json: &str,
    page_idx: usize,
    target: &str,
) -> Result<String, JsValue> {
    inner_op_export_code(doc_json, page_idx, target).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_op_lint_json(doc_json: &str, page_idx: usize) -> Result<String, JsValue> {
    inner_op_lint_json(doc_json, page_idx).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_op_generate_offline_json(
    prompt: &str,
    base_doc_json: Option<String>,
    page_idx: usize,
) -> Result<String, JsValue> {
    inner_op_generate_offline_json(prompt, base_doc_json.as_deref(), page_idx).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_op_extract_text_index(doc_json: &str) -> Result<String, JsValue> {
    inner_op_extract_text_index(doc_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_op_format_markdown_block(doc_json: &str) -> Result<String, JsValue> {
    inner_op_format_markdown_block(doc_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_op_extract_from_markdown_json(markdown: &str) -> Result<String, JsValue> {
    inner_op_extract_from_markdown_json(markdown).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_op_wcag_contrast(fg_hex: &str, bg_hex: &str) -> Option<f32> {
    wcag_contrast_ratio(fg_hex, bg_hex)
}

// ---------------------------------------------------------------------------
// 5. Noema Memory Engine (`openlark_core::noema`)
// ---------------------------------------------------------------------------

pub fn inner_noema_new_state_json() -> Result<String, String> {
    let state = NoemaMemoryState::default();
    serialize_json(&state)
}

pub fn inner_noema_submit_candidate_json(
    state_json: &str,
    req_json: &str,
    actor: &str,
    now_label: &str,
) -> Result<String, String> {
    let mut state: NoemaMemoryState =
        serde_json::from_str(state_json).map_err(|e| format!("invalid NoemaMemoryState: {e}"))?;
    let req: NoemaRememberRequest =
        serde_json::from_str(req_json).map_err(|e| format!("invalid NoemaRememberRequest: {e}"))?;
    let outcome = submit_candidate(&mut state, req, actor, now_label);
    serialize_json(&json!({ "state": state, "outcome": outcome }))
}

pub fn inner_noema_review_decide_json(
    state_json: &str,
    candidate_id: &str,
    action_json: &str,
    actor: &str,
    now_label: &str,
) -> Result<String, String> {
    let mut state: NoemaMemoryState =
        serde_json::from_str(state_json).map_err(|e| format!("invalid NoemaMemoryState: {e}"))?;
    let action: NoemaReviewAction = serde_json::from_str(action_json)
        .map_err(|e| format!("invalid NoemaReviewAction JSON: {e}"))?;
    let outcome = review_decide(&mut state, candidate_id, action, actor, now_label)?;
    serialize_json(&json!({ "state": state, "outcome": outcome }))
}

pub fn inner_noema_fusion_recall_json(state_json: &str, req_json: &str) -> Result<String, String> {
    let state: NoemaMemoryState =
        serde_json::from_str(state_json).map_err(|e| format!("invalid NoemaMemoryState: {e}"))?;
    let req: NoemaRecallRequest =
        serde_json::from_str(req_json).map_err(|e| format!("invalid NoemaRecallRequest: {e}"))?;
    let pack = fusion_recall(&state, &req.query, req.budget_tokens, req.limit);
    serialize_json(&pack)
}

pub fn inner_noema_distill_doc_json(
    state_json: &str,
    doc_id: u64,
    doc_title: &str,
    markdown: &str,
    actor: &str,
    now_label: &str,
) -> Result<String, String> {
    let mut state: NoemaMemoryState =
        serde_json::from_str(state_json).map_err(|e| format!("invalid NoemaMemoryState: {e}"))?;
    let outcome = distill_doc_to_candidates(
        &mut state,
        doc_id,
        doc_title,
        markdown,
        None,
        actor,
        now_label,
    );
    serialize_json(&json!({ "state": state, "outcome": outcome }))
}

pub fn inner_noema_forget_memory_json(
    state_json: &str,
    memory_id: &str,
    hard: bool,
    actor: &str,
    now_label: &str,
) -> Result<String, String> {
    let mut state: NoemaMemoryState =
        serde_json::from_str(state_json).map_err(|e| format!("invalid NoemaMemoryState: {e}"))?;
    let mode = forget_memory(&mut state, memory_id, hard, actor, now_label)?;
    serialize_json(&json!({ "state": state, "mode": mode }))
}

pub fn inner_noema_page_index_json(state_json: &str) -> Result<String, String> {
    let state: NoemaMemoryState =
        serde_json::from_str(state_json).map_err(|e| format!("invalid NoemaMemoryState: {e}"))?;
    let idx = NoemaPageIndex::build(&state.memories);
    serialize_json(&idx)
}

#[wasm_bindgen]
pub fn wasm_noema_contains_secret(text: &str) -> bool {
    contains_secret_material(text)
}

#[wasm_bindgen]
pub fn wasm_noema_new_state_json() -> Result<String, JsValue> {
    inner_noema_new_state_json().map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_noema_submit_candidate_json(
    state_json: &str,
    req_json: &str,
    actor: &str,
    now_label: &str,
) -> Result<String, JsValue> {
    inner_noema_submit_candidate_json(state_json, req_json, actor, now_label).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_noema_review_decide_json(
    state_json: &str,
    candidate_id: &str,
    action_json: &str,
    actor: &str,
    now_label: &str,
) -> Result<String, JsValue> {
    inner_noema_review_decide_json(state_json, candidate_id, action_json, actor, now_label)
        .map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_noema_fusion_recall_json(state_json: &str, req_json: &str) -> Result<String, JsValue> {
    inner_noema_fusion_recall_json(state_json, req_json).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_noema_distill_doc_json(
    state_json: &str,
    doc_id: f64,
    doc_title: &str,
    markdown: &str,
    actor: &str,
    now_label: &str,
) -> Result<String, JsValue> {
    inner_noema_distill_doc_json(
        state_json,
        doc_id as u64,
        doc_title,
        markdown,
        actor,
        now_label,
    )
    .map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_noema_forget_memory_json(
    state_json: &str,
    memory_id: &str,
    hard: bool,
    actor: &str,
    now_label: &str,
) -> Result<String, JsValue> {
    inner_noema_forget_memory_json(state_json, memory_id, hard, actor, now_label).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_noema_page_index_json(state_json: &str) -> Result<String, JsValue> {
    inner_noema_page_index_json(state_json).map_err(js_err)
}

// ---------------------------------------------------------------------------
// 6. LLM-Wiki & Code Knowledge Graph (`openlark_core::llm_wiki`)
// ---------------------------------------------------------------------------

pub fn inner_wiki_reverse_codebase_json(
    files_json: &str,
    opts_json: &str,
    noema_json: Option<&str>,
) -> Result<String, String> {
    let files: Vec<CodebaseFileInput> = serde_json::from_str(files_json)
        .map_err(|e| format!("invalid CodebaseFileInput[] JSON: {e}"))?;
    let opts: ReverseCodebaseOptions = serde_json::from_str(opts_json)
        .map_err(|e| format!("invalid ReverseCodebaseOptions JSON: {e}"))?;
    let mut noema: NoemaMemoryState = match noema_json {
        Some(raw) if !raw.trim().is_empty() => serde_json::from_str(raw)
            .map_err(|e| format!("invalid NoemaMemoryState JSON: {e}"))?,
        _ => NoemaMemoryState::default(),
    };
    let outcome = reverse_engineer_codebase(&files, opts, &mut noema);
    let mermaid = outcome.wiki.knowledge_graph.to_mermaid(64);
    let board_doc = outcome.wiki.knowledge_graph.to_whiteboard(1, 64);
    let index_md = outcome.wiki.render_index_md();
    serialize_json(&json!({
        "outcome": outcome,
        "noema": noema,
        "mermaid": mermaid,
        "whiteboard": board_doc,
        "indexMarkdown": index_md,
    }))
}

pub fn inner_wiki_lint_json(wiki_json: &str, now_label: &str) -> Result<String, String> {
    let mut wiki: LlmWiki =
        serde_json::from_str(wiki_json).map_err(|e| format!("invalid LlmWiki JSON: {e}"))?;
    let report = wiki.lint(None, None, now_label);
    serialize_json(&json!({ "wiki": wiki, "report": report }))
}

pub fn inner_wiki_query_json(
    wiki_json: &str,
    noema_json: Option<&str>,
    question: &str,
    file_back: bool,
    now_label: &str,
) -> Result<String, String> {
    let mut wiki: LlmWiki =
        serde_json::from_str(wiki_json).map_err(|e| format!("invalid LlmWiki JSON: {e}"))?;
    let noema: NoemaMemoryState = match noema_json {
        Some(raw) if !raw.trim().is_empty() => serde_json::from_str(raw)
            .map_err(|e| format!("invalid NoemaMemoryState JSON: {e}"))?,
        _ => NoemaMemoryState::default(),
    };
    let res = wiki.query(question, &noema, file_back, now_label);
    serialize_json(&json!({ "wiki": wiki, "result": res }))
}

pub fn inner_wiki_kg_to_mermaid(kg_json: &str, max_nodes: usize) -> Result<String, String> {
    let kg: CodeKnowledgeGraph = serde_json::from_str(kg_json)
        .map_err(|e| format!("invalid CodeKnowledgeGraph JSON: {e}"))?;
    Ok(kg.to_mermaid(if max_nodes == 0 { 64 } else { max_nodes }))
}

pub fn inner_wiki_kg_to_board_json(
    kg_json: &str,
    doc_id: u64,
    max_nodes: usize,
) -> Result<String, String> {
    let kg: CodeKnowledgeGraph = serde_json::from_str(kg_json)
        .map_err(|e| format!("invalid CodeKnowledgeGraph JSON: {e}"))?;
    let doc = kg.to_whiteboard(doc_id, if max_nodes == 0 { 64 } else { max_nodes });
    serialize_json(&doc)
}

#[wasm_bindgen]
pub fn wasm_wiki_reverse_codebase_json(
    files_json: &str,
    opts_json: &str,
    noema_json: Option<String>,
) -> Result<String, JsValue> {
    inner_wiki_reverse_codebase_json(files_json, opts_json, noema_json.as_deref()).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_wiki_lint_json(wiki_json: &str, now_label: &str) -> Result<String, JsValue> {
    inner_wiki_lint_json(wiki_json, now_label).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_wiki_query_json(
    wiki_json: &str,
    noema_json: Option<String>,
    question: &str,
    file_back: bool,
    now_label: &str,
) -> Result<String, JsValue> {
    inner_wiki_query_json(
        wiki_json,
        noema_json.as_deref(),
        question,
        file_back,
        now_label,
    )
    .map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_wiki_extract_wikilinks_json(markdown: &str) -> Result<String, JsValue> {
    serialize_json(&extract_wikilinks(markdown)).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_wiki_normalize_slug(raw: &str) -> String {
    normalize_slug(raw)
}

#[wasm_bindgen]
pub fn wasm_wiki_kg_to_mermaid(kg_json: &str, max_nodes: usize) -> Result<String, JsValue> {
    inner_wiki_kg_to_mermaid(kg_json, max_nodes).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_wiki_kg_to_board_json(
    kg_json: &str,
    doc_id: f64,
    max_nodes: usize,
) -> Result<String, JsValue> {
    inner_wiki_kg_to_board_json(kg_json, doc_id as u64, max_nodes).map_err(js_err)
}

// ---------------------------------------------------------------------------
// 7. Local AI Tool Registry (`openlark_core::sdk`)
// ---------------------------------------------------------------------------

#[wasm_bindgen]
pub fn wasm_list_local_tools_json() -> Result<String, JsValue> {
    serialize_json(&list_local_tools()).map_err(js_err)
}

#[wasm_bindgen]
pub fn wasm_dispatch_tool_json(name: &str, args_json: &str) -> Result<String, JsValue> {
    let args: Value =
        serde_json::from_str(args_json).map_err(|e| js_err(format!("invalid args JSON: {e}")))?;
    let res = inner_dispatch_tool_wasm(name, &args).map_err(js_err)?;
    serialize_json(&res).map_err(js_err)
}

/// Dispatches in-memory stateless local tools usable directly inside WASM/TypeScript runtimes.
pub fn inner_dispatch_tool_wasm(name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "op_create_starter" => {
            let kind = args
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("ui-card");
            let doc_json = inner_op_create_starter_json(kind)?;
            serde_json::from_str(&doc_json).map_err(|e| e.to_string())
        }
        "op_export_code" => {
            let doc_str = serde_json::to_string(
                args.get("doc").ok_or("missing `doc` field in args")?,
            )
            .map_err(|e| e.to_string())?;
            let page_idx = args.get("pageIndex").and_then(Value::as_u64).unwrap_or(0) as usize;
            let target = args
                .get("target")
                .and_then(Value::as_str)
                .unwrap_or("react");
            let code = inner_op_export_code(&doc_str, page_idx, target)?;
            Ok(json!({ "target": target, "code": code }))
        }
        "noema_contains_secret" => {
            let text = args.get("text").and_then(Value::as_str).unwrap_or("");
            Ok(json!({ "containsSecret": contains_secret_material(text) }))
        }
        _ => Err(format!(
            "tool `{name}` requires local filesystem or an active client state; use the dedicated SDK facade method"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ooxml_zip_docx_xlsx_and_board_roundtrip() {
        let zip_in = json!([
            { "name": "hello.txt", "dataBase64": B64.encode(b"OpenLark WASM SDK") }
        ]);
        let zip_bytes = inner_create_zip_json(&zip_in.to_string(), true).unwrap();
        let listed = inner_list_zip_json(&zip_bytes).unwrap();
        assert!(listed.contains("hello.txt"));
        assert_eq!(
            inner_read_zip_entry(&zip_bytes, "hello.txt").unwrap(),
            b"OpenLark WASM SDK"
        );

        let blocks = serde_json::to_string(&parse_markdown("# Title\n\nBody paragraph")).unwrap();
        let docx = inner_build_docx_json(&blocks, "Test").unwrap();
        let parsed = inner_parse_docx_json(&docx).unwrap();
        assert!(parsed.contains("Body paragraph"));

        let eval = inner_eval_sheet_json(r#"{"0:0":"10","1:0":"20","2:0":"=SUM(A1:A2)"}"#).unwrap();
        let eval_v: Value = serde_json::from_str(&eval).unwrap();
        assert_eq!(eval_v["2:0"], 30.0);

        let mmd = inner_from_mermaid_json("flowchart LR\nA[CLI] --> B[KG]").unwrap();
        let svg = inner_render_board_svg_json(&mmd).unwrap();
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn collab_binary_protocol_roundtrip() {
        let mut doc = Doc::new(1).unwrap();
        let op = doc.create_block("paragraph", ROOT, 0).unwrap();
        let block = match op {
            Op::BCreate { id, .. } => id,
            _ => unreachable!(),
        };
        doc.insert_text(block, 0, "Rust WASM").unwrap();
        let snap = doc.encode_state().unwrap();
        let mut restored = Doc::from_state(2, &snap).unwrap();
        assert_eq!(restored.text(block).unwrap(), "Rust WASM");

        let msg_json = r#"{"type":"hello","docId":7,"clientId":1,"lastSeq":0,"historyEpoch":1}"#;
        let bytes = inner_encode_client_msg_json(msg_json).unwrap();
        let back = inner_decode_client_msg_json(&bytes).unwrap();
        assert!(back.contains("\"docId\":7"));
    }

    #[test]
    fn openpencil_noema_and_wiki_reverse_work() {
        let starter = inner_op_create_starter_json("ui-card").unwrap();
        let code = inner_op_export_code(&starter, 0, "react").unwrap();
        assert!(code.contains("export function"));
        let lint = inner_op_lint_json(&starter, 0).unwrap();
        assert!(lint.starts_with('['));

        let st = inner_noema_new_state_json().unwrap();
        let blocked = inner_noema_submit_candidate_json(
            &st,
            r#"{"text":"OPENAI_API_KEY=sk-proj-secretvalue1234567890"}"#,
            "sdk",
            "now",
        )
        .unwrap();
        assert!(blocked.contains("rejected_secret"));

        let files = json!([
            { "relPath": "Cargo.toml", "content": "[package]\nname = \"demo-app\"\nversion = \"0.1.0\"" },
            { "relPath": "src/lib.rs", "content": "pub struct Engine;\npub fn boot() -> &'static str { \"ok\" }" }
        ]);
        let opts = r#"{"name":"Demo Wiki","nowLabel":"2026-12-07","autoAcceptMemories":true}"#;
        let out = inner_wiki_reverse_codebase_json(&files.to_string(), opts, None).unwrap();
        assert!(out.contains("mermaid"));
        assert!(out.contains("whiteboard"));
    }
}
