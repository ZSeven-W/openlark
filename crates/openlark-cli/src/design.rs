//! Local (offline) and remote OpenPencil (`.op`) CLI subcommands and MCP tools.
//!
//! Uses only OpenLark's built-in pure-Rust OpenPencil engine and Built-in AI Harness
//! (no external CLI agent or external desktop MCP bridges).

use std::fs;
use std::path::Path;

use openlark_core::client::OpenLarkHttpClient;
use openlark_core::openpencil::{
    analyze_op_dsl, answer_op_dsl_question, create_starter_op_doc, export_op_code,
    format_openpencil_markdown_block, generate_op_design_offline, lint_op_document,
    render_op_to_svg, DesignAiGenerateRequest, OpCodeTarget, OpDocument, OpTemplateKind,
};
use serde_json::{json, Value};

use crate::cli::DesignCommand;
use crate::error::{CliError, CliResult};
use crate::local::CommandOutput;

fn write_text_file(path: &Path, content: &str) -> CliResult<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, content)?;
    Ok(())
}

fn read_op_file(path: &Path) -> CliResult<OpDocument> {
    let raw = fs::read_to_string(path)?;
    OpDocument::from_op_json(&raw).map_err(CliError::Message)
}

fn make_remote_client(server: Option<&str>, token: Option<&str>) -> CliResult<OpenLarkHttpClient> {
    let url = server
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            CliError::Message("this command requires --server <url> or OPENLARK_SERVER".to_string())
        })?;
    let mut client = OpenLarkHttpClient::new(url)?;
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        client.set_bearer_token(Some(tok.to_string()));
    }
    Ok(client)
}

pub fn run_design(cmd: DesignCommand) -> CliResult<CommandOutput> {
    match cmd {
        DesignCommand::New {
            template,
            title,
            out,
        } => {
            let kind = OpTemplateKind::from_str_loose(&template).ok_or_else(|| {
                CliError::Message(format!(
                    "unknown template '{template}'; available: ui-card, mobile-screen, landing-hero, architecture-diagram, component-kit"
                ))
            })?;
            let mut doc = create_starter_op_doc(kind);
            if let Some(t) = title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                doc.name = t.to_string();
            }
            let pretty = doc.to_op_json_pretty()?;
            if let Some(out_path) = out {
                write_text_file(&out_path, &pretty)?;
                Ok(CommandOutput::Json(json!({
                    "ok": true,
                    "path": out_path.display().to_string(),
                    "template": kind.slug(),
                    "title": doc.name,
                    "pages": doc.pages.len(),
                    "nodes": doc.total_node_count(),
                })))
            } else {
                Ok(CommandOutput::Raw(pretty))
            }
        }
        DesignCommand::Lint { file, page } => {
            let doc = read_op_file(&file)?;
            if page >= doc.pages.len() {
                return Err(CliError::Message(format!(
                    "page {page} out of bounds (document has {} page(s))",
                    doc.pages.len()
                )));
            }
            let issues = lint_op_document(&doc, page);
            Ok(CommandOutput::Json(json!({
                "file": file.display().to_string(),
                "name": doc.name,
                "page": page,
                "issueCount": issues.len(),
                "issues": issues,
            })))
        }
        DesignCommand::Svg { file, page, out } => {
            let doc = read_op_file(&file)?;
            if page >= doc.pages.len() {
                return Err(CliError::Message(format!(
                    "page {page} out of bounds (document has {} page(s))",
                    doc.pages.len()
                )));
            }
            let svg = render_op_to_svg(&doc, page);
            if let Some(out_path) = out {
                write_text_file(&out_path, &svg)?;
                Ok(CommandOutput::Json(json!({
                    "ok": true,
                    "path": out_path.display().to_string(),
                    "page": page,
                    "bytes": svg.len(),
                })))
            } else {
                Ok(CommandOutput::Raw(svg))
            }
        }
        DesignCommand::Code {
            file,
            target,
            page,
            out,
        } => {
            let parsed_target = OpCodeTarget::from_str_loose(&target).ok_or_else(|| {
                CliError::Message(format!(
                    "unsupported target '{target}'; expected html, react, css, or arkts"
                ))
            })?;
            let doc = read_op_file(&file)?;
            if page >= doc.pages.len() {
                return Err(CliError::Message(format!(
                    "page {page} out of bounds (document has {} page(s))",
                    doc.pages.len()
                )));
            }
            let code = export_op_code(&doc, page, parsed_target);
            if let Some(out_path) = out {
                write_text_file(&out_path, &code)?;
                Ok(CommandOutput::Json(json!({
                    "ok": true,
                    "path": out_path.display().to_string(),
                    "target": parsed_target.as_str(),
                    "page": page,
                    "bytes": code.len(),
                })))
            } else {
                Ok(CommandOutput::Raw(code))
            }
        }
        DesignCommand::Generate {
            prompt,
            file,
            out,
            page,
            mode,
            server,
            token,
            design_id,
        } => {
            if let (Some(srv), Some(did)) = (server.as_deref(), design_id) {
                let client = make_remote_client(Some(srv), token.as_deref())?;
                let resp = client.ai_generate_design(
                    did,
                    &DesignAiGenerateRequest {
                        prompt,
                        page: Some(page),
                        mode: Some(mode),
                    },
                )?;
                if let Some(out_path) = out {
                    write_text_file(&out_path, &resp.design.op_json)?;
                }
                return Ok(CommandOutput::Json(serde_json::to_value(resp)?));
            }

            let base_doc = match &file {
                Some(path) => Some(read_op_file(path)?),
                None => None,
            };
            let replace_mode = mode.eq_ignore_ascii_case("replace");
            let base_ref = if replace_mode { None } else { base_doc.as_ref() };
            let (doc, summary) = generate_op_design_offline(base_ref, &prompt, page);
            let pretty = doc.to_op_json_pretty()?;
            let target_out = out.or(file);
            if let Some(out_path) = target_out {
                write_text_file(&out_path, &pretty)?;
                Ok(CommandOutput::Json(json!({
                    "ok": true,
                    "engine": "builtin-offline",
                    "path": out_path.display().to_string(),
                    "title": doc.name,
                    "pages": doc.pages.len(),
                    "nodes": doc.total_node_count(),
                    "summary": summary,
                })))
            } else {
                Ok(CommandOutput::Json(json!({
                    "ok": true,
                    "engine": "builtin-offline",
                    "title": doc.name,
                    "pages": doc.pages.len(),
                    "nodes": doc.total_node_count(),
                    "summary": summary,
                    "opJson": pretty,
                })))
            }
        }
        DesignCommand::Push {
            file,
            server,
            token,
            title,
            id,
        } => {
            let doc = read_op_file(&file)?;
            let pretty = doc.to_op_json_pretty()?;
            let client = make_remote_client(server.as_deref(), token.as_deref())?;
            let rec = if let Some(design_id) = id {
                client.update_design(design_id, title.as_deref(), &pretty)?
            } else {
                client.import_design_op(&pretty, title.as_deref())?
            };
            Ok(CommandOutput::Json(serde_json::to_value(rec)?))
        }
        DesignCommand::Pull {
            id,
            server,
            token,
            out,
        } => {
            let client = make_remote_client(server.as_deref(), token.as_deref())?;
            let rec = client.get_design(id)?;
            if let Some(out_path) = out {
                write_text_file(&out_path, &rec.op_json)?;
                Ok(CommandOutput::Json(json!({
                    "ok": true,
                    "id": rec.id,
                    "title": rec.title,
                    "version": rec.version,
                    "path": out_path.display().to_string(),
                })))
            } else {
                Ok(CommandOutput::Json(serde_json::to_value(rec)?))
            }
        }
        DesignCommand::Ask {
            file,
            question,
            json,
        } => {
            let doc = read_op_file(&file)?;
            let source_label = file
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| doc.name.clone());
            if json {
                let analysis = analyze_op_dsl(&doc, &source_label);
                Ok(CommandOutput::Json(serde_json::to_value(&analysis)?))
            } else {
                Ok(CommandOutput::Raw(answer_op_dsl_question(
                    &doc,
                    &source_label,
                    &question,
                )))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// CLI MCP Server OpenPencil Tool Definitions & Dispatcher
// ---------------------------------------------------------------------------

pub fn list_design_mcp_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "design_list",
            "description": "List local .op design files in a directory or remote OpenLark workspace designs",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "dir": { "type": "string" },
                    "server": { "type": "string" },
                    "token": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "design_get",
            "description": "Read a local .op file or remote OpenLark design by ID",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": { "type": "string" },
                    "designId": { "type": "integer" },
                    "server": { "type": "string" },
                    "token": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "design_create",
            "description": "Create an OpenPencil .op design from a template or JSON (local file or remote server)",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "template": {
                        "type": "string",
                        "enum": ["ui-card", "mobile-screen", "landing-hero", "architecture-diagram", "component-kit"]
                    },
                    "opJson": { "type": "string" },
                    "file": { "type": "string" },
                    "server": { "type": "string" },
                    "token": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "design_update_node",
            "description": "Update a node inside a local .op file or remote OpenLark design",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": { "type": "string" },
                    "designId": { "type": "integer" },
                    "nodeId": { "type": "string" },
                    "page": { "type": "integer" },
                    "name": { "type": "string" },
                    "text": { "type": "string" },
                    "content": { "type": "string" },
                    "fill": { "type": "string" },
                    "dx": { "type": "number" },
                    "dy": { "type": "number" },
                    "width": { "type": "number" },
                    "height": { "type": "number" },
                    "visible": { "type": "boolean" },
                    "locked": { "type": "boolean" },
                    "server": { "type": "string" },
                    "token": { "type": "string" }
                },
                "required": ["nodeId"]
            }
        }),
        json!({
            "name": "design_export_svg",
            "description": "Render a local .op file, inline opJson, or remote design to SVG",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": { "type": "string" },
                    "opJson": { "type": "string" },
                    "designId": { "type": "integer" },
                    "page": { "type": "integer" },
                    "out": { "type": "string" },
                    "server": { "type": "string" },
                    "token": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "design_export_code",
            "description": "Export a local .op file, inline opJson, or remote design to html, react, css, or arkts",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": { "type": "string" },
                    "opJson": { "type": "string" },
                    "designId": { "type": "integer" },
                    "target": { "type": "string", "enum": ["html", "react", "css", "arkts"] },
                    "page": { "type": "integer" },
                    "server": { "type": "string" },
                    "token": { "type": "string" }
                },
                "required": ["target"]
            }
        }),
        json!({
            "name": "design_lint",
            "description": "Run OpenPencil design lint checks on a local .op file, inline opJson, or remote design",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": { "type": "string" },
                    "opJson": { "type": "string" },
                    "designId": { "type": "integer" },
                    "page": { "type": "integer" },
                    "server": { "type": "string" },
                    "token": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "design_ai_generate",
            "description": "Generate or refine an OpenPencil design via OpenLark's Built-in AI Harness",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "prompt": { "type": "string" },
                    "file": { "type": "string" },
                    "out": { "type": "string" },
                    "designId": { "type": "integer" },
                    "page": { "type": "integer" },
                    "mode": { "type": "string", "enum": ["refine", "replace"] },
                    "server": { "type": "string" },
                    "token": { "type": "string" }
                },
                "required": ["prompt"]
            }
        }),
        json!({
            "name": "doc_insert_openpencil",
            "description": "Append a fenced ```openpencil block containing .op JSON into a Markdown file or remote Cloud Doc",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": { "type": "string" },
                    "docId": { "type": "integer" },
                    "designFile": { "type": "string" },
                    "designId": { "type": "integer" },
                    "opJson": { "type": "string" },
                    "template": { "type": "string" },
                    "page": { "type": "integer" },
                    "server": { "type": "string" },
                    "token": { "type": "string" }
                }
            }
        }),
    ]
}

/// Attempts to dispatch an OpenPencil MCP tool. Returns `None` if `name` is not a design tool.
pub fn try_dispatch_design_mcp_tool(name: &str, args: &Value) -> Option<Result<Value, String>> {
    match name {
        "design_list" => Some(mcp_design_list(args)),
        "design_get" => Some(mcp_design_get(args)),
        "design_create" => Some(mcp_design_create(args)),
        "design_update_node" => Some(mcp_design_update_node(args)),
        "design_export_svg" => Some(mcp_design_export_svg(args)),
        "design_export_code" => Some(mcp_design_export_code(args)),
        "design_lint" => Some(mcp_design_lint(args)),
        "design_ai_generate" => Some(mcp_design_ai_generate(args)),
        "doc_insert_openpencil" => Some(mcp_doc_insert_openpencil(args)),
        _ => None,
    }
}

fn load_doc_from_args(args: &Value) -> Result<OpDocument, String> {
    if let Some(op_json) = args.get("opJson").and_then(Value::as_str) {
        return OpDocument::from_op_json(op_json);
    }
    if let Some(file) = args.get("file").and_then(Value::as_str) {
        let raw = fs::read_to_string(file).map_err(|e| format!("read '{file}': {e}"))?;
        return OpDocument::from_op_json(&raw);
    }
    if let (Some(srv), Some(did)) = (
        args.get("server").and_then(Value::as_str),
        args.get("designId").and_then(Value::as_u64),
    ) {
        let client = make_remote_client(Some(srv), args.get("token").and_then(Value::as_str))
            .map_err(|e| e.to_string())?;
        let rec = client.get_design(did).map_err(|e| e.to_string())?;
        return OpDocument::from_op_json(&rec.op_json);
    }
    Err("provide 'file', 'opJson', or ('server' + 'designId')".to_string())
}

fn mcp_design_list(args: &Value) -> Result<Value, String> {
    if let Some(srv) = args.get("server").and_then(Value::as_str) {
        let client = make_remote_client(Some(srv), args.get("token").and_then(Value::as_str))
            .map_err(|e| e.to_string())?;
        let designs = client.list_designs().map_err(|e| e.to_string())?;
        return Ok(json!({ "designs": designs }));
    }
    let dir = args.get("dir").and_then(Value::as_str).unwrap_or(".");
    let mut files = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| format!("read dir '{dir}': {e}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("op") {
            let meta = fs::read_to_string(&path)
                .ok()
                .and_then(|s| OpDocument::from_op_json(&s).ok());
            files.push(json!({
                "path": path.display().to_string(),
                "name": meta.as_ref().map(|d| d.name.as_str()).unwrap_or(""),
                "pages": meta.as_ref().map(|d| d.pages.len()).unwrap_or(0),
                "nodes": meta.as_ref().map(OpDocument::total_node_count).unwrap_or(0),
            }));
        }
    }
    Ok(json!({ "dir": dir, "designs": files }))
}

fn mcp_design_get(args: &Value) -> Result<Value, String> {
    if let (Some(srv), Some(did)) = (
        args.get("server").and_then(Value::as_str),
        args.get("designId").and_then(Value::as_u64),
    ) {
        let client = make_remote_client(Some(srv), args.get("token").and_then(Value::as_str))
            .map_err(|e| e.to_string())?;
        let rec = client.get_design(did).map_err(|e| e.to_string())?;
        return serde_json::to_value(rec).map_err(|e| e.to_string());
    }
    let file = args
        .get("file")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing 'file' or ('server' + 'designId')".to_string())?;
    let raw = fs::read_to_string(file).map_err(|e| format!("read '{file}': {e}"))?;
    let doc = OpDocument::from_op_json(&raw)?;
    Ok(json!({
        "file": file,
        "name": doc.name,
        "version": doc.version,
        "pages": doc.pages.len(),
        "nodes": doc.total_node_count(),
        "opJson": raw,
    }))
}

fn mcp_design_create(args: &Value) -> Result<Value, String> {
    let mut doc = if let Some(op_json) = args.get("opJson").and_then(Value::as_str) {
        OpDocument::from_op_json(op_json)?
    } else {
        let tpl = args
            .get("template")
            .and_then(Value::as_str)
            .unwrap_or("ui-card");
        let kind = OpTemplateKind::from_str_loose(tpl)
            .ok_or_else(|| format!("unknown template '{tpl}'"))?;
        create_starter_op_doc(kind)
    };
    if let Some(title) = args
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        doc.name = title.to_string();
    }
    let pretty = doc.to_op_json_pretty()?;
    if let Some(srv) = args.get("server").and_then(Value::as_str) {
        let client = make_remote_client(Some(srv), args.get("token").and_then(Value::as_str))
            .map_err(|e| e.to_string())?;
        let rec = client
            .create_design(&doc.name, &pretty)
            .map_err(|e| e.to_string())?;
        return serde_json::to_value(rec).map_err(|e| e.to_string());
    }
    if let Some(file) = args.get("file").and_then(Value::as_str) {
        write_text_file(Path::new(file), &pretty).map_err(|e| e.to_string())?;
        return Ok(json!({
            "ok": true,
            "file": file,
            "name": doc.name,
            "pages": doc.pages.len(),
            "nodes": doc.total_node_count(),
        }));
    }
    Ok(json!({
        "name": doc.name,
        "pages": doc.pages.len(),
        "nodes": doc.total_node_count(),
        "opJson": pretty,
    }))
}

fn mcp_design_update_node(args: &Value) -> Result<Value, String> {
    let node_id = args
        .get("nodeId")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing 'nodeId'".to_string())?;
    let page_idx = args.get("page").and_then(Value::as_u64).unwrap_or(0) as usize;
    let mut doc = load_doc_from_args(args)?;
    if doc.find_node(page_idx, node_id).is_none() {
        return Err(format!("node '{node_id}' not found on page {page_idx}"));
    }
    if let Some(text) = args
        .get("text")
        .or_else(|| args.get("content"))
        .and_then(Value::as_str)
    {
        doc.update_node_text(page_idx, node_id, text);
    }
    if let Some(fill) = args.get("fill").and_then(Value::as_str) {
        doc.update_node_fill(page_idx, node_id, fill);
    }
    if args.get("dx").is_some() || args.get("dy").is_some() {
        let dx = args.get("dx").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let dy = args.get("dy").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        doc.move_node(page_idx, node_id, dx, dy);
    }
    if let (Some(w), Some(h)) = (
        args.get("width").and_then(Value::as_f64),
        args.get("height").and_then(Value::as_f64),
    ) {
        doc.resize_node(page_idx, node_id, w as f32, h as f32);
    }
    if let Some(node) = doc.find_node_mut(page_idx, node_id) {
        if let Some(name) = args.get("name").and_then(Value::as_str) {
            node.name = Some(name.to_string());
        }
        if let Some(vis) = args.get("visible").and_then(Value::as_bool) {
            node.visible = vis;
        }
        if let Some(locked) = args.get("locked").and_then(Value::as_bool) {
            node.locked = locked;
        }
    }
    let pretty = doc.to_op_json_pretty()?;
    if let (Some(srv), Some(did)) = (
        args.get("server").and_then(Value::as_str),
        args.get("designId").and_then(Value::as_u64),
    ) {
        let client = make_remote_client(Some(srv), args.get("token").and_then(Value::as_str))
            .map_err(|e| e.to_string())?;
        let rec = client
            .update_design(did, Some(&doc.name), &pretty)
            .map_err(|e| e.to_string())?;
        return serde_json::to_value(rec).map_err(|e| e.to_string());
    }
    if let Some(file) = args.get("file").and_then(Value::as_str) {
        write_text_file(Path::new(file), &pretty).map_err(|e| e.to_string())?;
    }
    Ok(json!({
        "ok": true,
        "nodeId": node_id,
        "page": page_idx,
        "opJson": pretty,
    }))
}

fn mcp_design_export_svg(args: &Value) -> Result<Value, String> {
    let page_idx = args.get("page").and_then(Value::as_u64).unwrap_or(0) as usize;
    let doc = load_doc_from_args(args)?;
    if page_idx >= doc.pages.len() {
        return Err(format!("page {page_idx} out of bounds"));
    }
    let svg = render_op_to_svg(&doc, page_idx);
    if let Some(out) = args.get("out").and_then(Value::as_str) {
        write_text_file(Path::new(out), &svg).map_err(|e| e.to_string())?;
    }
    Ok(json!({ "page": page_idx, "svg": svg }))
}

fn mcp_design_export_code(args: &Value) -> Result<Value, String> {
    let target_str = args
        .get("target")
        .and_then(Value::as_str)
        .unwrap_or("html");
    let target = OpCodeTarget::from_str_loose(target_str)
        .ok_or_else(|| format!("unsupported target '{target_str}'"))?;
    let page_idx = args.get("page").and_then(Value::as_u64).unwrap_or(0) as usize;
    let doc = load_doc_from_args(args)?;
    if page_idx >= doc.pages.len() {
        return Err(format!("page {page_idx} out of bounds"));
    }
    let code = export_op_code(&doc, page_idx, target);
    Ok(json!({
        "page": page_idx,
        "target": target.as_str(),
        "code": code,
    }))
}

fn mcp_design_lint(args: &Value) -> Result<Value, String> {
    let page_idx = args.get("page").and_then(Value::as_u64).unwrap_or(0) as usize;
    let doc = load_doc_from_args(args)?;
    if page_idx >= doc.pages.len() {
        return Err(format!("page {page_idx} out of bounds"));
    }
    let issues = lint_op_document(&doc, page_idx);
    Ok(json!({
        "page": page_idx,
        "issueCount": issues.len(),
        "issues": issues,
    }))
}

fn mcp_design_ai_generate(args: &Value) -> Result<Value, String> {
    let prompt = args
        .get("prompt")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing 'prompt'".to_string())?;
    let page_idx = args.get("page").and_then(Value::as_u64).unwrap_or(0) as usize;
    let mode = args.get("mode").and_then(Value::as_str).unwrap_or("refine");

    if let (Some(srv), Some(did)) = (
        args.get("server").and_then(Value::as_str),
        args.get("designId").and_then(Value::as_u64),
    ) {
        let client = make_remote_client(Some(srv), args.get("token").and_then(Value::as_str))
            .map_err(|e| e.to_string())?;
        let resp = client
            .ai_generate_design(
                did,
                &DesignAiGenerateRequest {
                    prompt: prompt.to_string(),
                    page: Some(page_idx),
                    mode: Some(mode.to_string()),
                },
            )
            .map_err(|e| e.to_string())?;
        return serde_json::to_value(resp).map_err(|e| e.to_string());
    }

    let base_doc = if args.get("file").is_some() || args.get("opJson").is_some() {
        Some(load_doc_from_args(args)?)
    } else {
        None
    };
    let replace = mode.eq_ignore_ascii_case("replace");
    let base_ref = if replace { None } else { base_doc.as_ref() };
    let (doc, summary) = generate_op_design_offline(base_ref, prompt, page_idx);
    let pretty = doc.to_op_json_pretty()?;
    let target_out = args
        .get("out")
        .and_then(Value::as_str)
        .or_else(|| args.get("file").and_then(Value::as_str));
    if let Some(out_path) = target_out {
        write_text_file(Path::new(out_path), &pretty).map_err(|e| e.to_string())?;
    }
    Ok(json!({
        "ok": true,
        "engine": "builtin-offline",
        "summary": summary,
        "nodes": doc.total_node_count(),
        "opJson": pretty,
    }))
}

fn mcp_doc_insert_openpencil(args: &Value) -> Result<Value, String> {
    let mut op_doc = if let Some(op_json) = args.get("opJson").and_then(Value::as_str) {
        OpDocument::from_op_json(op_json)?
    } else if let Some(df) = args.get("designFile").and_then(Value::as_str) {
        let raw = fs::read_to_string(df).map_err(|e| format!("read '{df}': {e}"))?;
        OpDocument::from_op_json(&raw)?
    } else if let (Some(srv), Some(did)) = (
        args.get("server").and_then(Value::as_str),
        args.get("designId").and_then(Value::as_u64),
    ) {
        let client = make_remote_client(Some(srv), args.get("token").and_then(Value::as_str))
            .map_err(|e| e.to_string())?;
        let rec = client.get_design(did).map_err(|e| e.to_string())?;
        OpDocument::from_op_json(&rec.op_json)?
    } else {
        let tpl = args
            .get("template")
            .and_then(Value::as_str)
            .unwrap_or("ui-card");
        let kind = OpTemplateKind::from_str_loose(tpl)
            .ok_or_else(|| format!("unknown template '{tpl}'"))?;
        create_starter_op_doc(kind)
    };

    if let Some(did) = args.get("designId").and_then(Value::as_u64) {
        op_doc
            .extra
            .insert("x-openlark-design-id".to_string(), json!(did));
    }
    if let Some(page) = args.get("page").and_then(Value::as_u64) {
        op_doc
            .extra
            .insert("x-openlark-page".to_string(), json!(page));
    }
    let fenced_block = format_openpencil_markdown_block(&op_doc)?;

    if let (Some(srv), Some(doc_id)) = (
        args.get("server").and_then(Value::as_str),
        args.get("docId").and_then(Value::as_u64),
    ) {
        let client = make_remote_client(Some(srv), args.get("token").and_then(Value::as_str))
            .map_err(|e| e.to_string())?;
        let resp = client
            .call_tool(
                "doc_insert_openpencil",
                json!({
                    "docId": doc_id,
                    "designId": args.get("designId").and_then(Value::as_u64),
                    "opJson": op_doc.to_op_json_pretty()?,
                    "page": args.get("page").and_then(Value::as_u64),
                }),
            )
            .map_err(|e| e.to_string())?;
        return Ok(resp);
    }

    let md_file = args
        .get("file")
        .and_then(Value::as_str)
        .ok_or_else(|| "provide 'file' (Markdown path) or ('server' + 'docId')".to_string())?;
    let mut existing = if Path::new(md_file).exists() {
        fs::read_to_string(md_file).map_err(|e| format!("read '{md_file}': {e}"))?
    } else {
        String::new()
    };
    if !existing.is_empty() && !existing.ends_with('\n') {
        existing.push('\n');
    }
    if !existing.is_empty() {
        existing.push('\n');
    }
    existing.push_str(&fenced_block);
    existing.push('\n');
    write_text_file(Path::new(md_file), &existing).map_err(|e| e.to_string())?;
    Ok(json!({
        "ok": true,
        "file": md_file,
        "block": fenced_block,
    }))
}
