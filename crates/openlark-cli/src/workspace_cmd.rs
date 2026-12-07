use std::fs;
use std::path::{Path, PathBuf};

use openlark_core::client::OpenLarkHttpClient;
use openlark_core::model::{
    BaseStatus, BoardNode, CreateBaseRecordRequest, CreateDocRequest, PatchBaseRecordRequest,
    ShareEntry, ShareLinkInfo, SheetCellPatch, SheetCellsPatchRequest,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::cli::{
    AdminCommand, AiCommand, AuthCommand, ChatCommand, CollabCommand, DriveCommand, RemoteConnArgs,
    WikiCommand, WorkspaceCommand,
};
use crate::error::{CliError, CliResult};
use crate::local::CommandOutput;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedSession {
    server: String,
    #[serde(default)]
    token: Option<String>,
}

fn default_session_path() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|home| PathBuf::from(home).join(".openlark/session.json"))
}

fn session_path_for(conn: &RemoteConnArgs) -> Option<PathBuf> {
    conn.session_file.clone().or_else(default_session_path)
}

fn load_saved_session(path: &Path) -> Option<SavedSession> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<SavedSession>(&raw).ok()
}

fn save_session(path: &Path, server: &str, token: Option<&str>) -> CliResult<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let payload = SavedSession {
        server: server.trim().trim_end_matches('/').to_string(),
        token: token.map(str::to_string),
    };
    fs::write(path, serde_json::to_string_pretty(&payload)?)?;
    Ok(())
}

pub(crate) fn resolve_server_and_token(
    conn: &RemoteConnArgs,
) -> (Option<String>, Option<String>, Option<PathBuf>) {
    let session_path = session_path_for(conn);
    let saved = session_path.as_deref().and_then(load_saved_session);

    let explicit_server = conn
        .server
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_end_matches('/').to_string());
    let explicit_token = conn
        .token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let server = explicit_server
        .clone()
        .or_else(|| saved.as_ref().map(|s| s.server.clone()))
        .filter(|s| !s.is_empty());

    let token = explicit_token.or_else(|| match (&server, &saved) {
        (Some(srv), Some(sess)) if sess.server == *srv => sess.token.clone(),
        _ => None,
    });

    (server, token, session_path)
}

pub(crate) fn connect(conn: &RemoteConnArgs) -> CliResult<OpenLarkHttpClient> {
    let (server, token, _) = resolve_server_and_token(conn);
    let server_url = server.ok_or_else(|| {
        CliError::Message(
            "command requires --server <url>, OPENLARK_SERVER, or a saved session".to_string(),
        )
    })?;
    let mut client = OpenLarkHttpClient::new(server_url)?;
    if let Some(tok) = token {
        client.set_bearer_token(Some(tok));
    }
    Ok(client)
}

fn connect_with_session(
    conn: &RemoteConnArgs,
) -> CliResult<(OpenLarkHttpClient, Option<PathBuf>)> {
    let (server, token, session_path) = resolve_server_and_token(conn);
    let server_url = server.ok_or_else(|| {
        CliError::Message(
            "command requires --server <url>, OPENLARK_SERVER, or a saved session".to_string(),
        )
    })?;
    let mut client = OpenLarkHttpClient::new(server_url)?;
    if let Some(tok) = token {
        client.set_bearer_token(Some(tok));
    }
    Ok((client, session_path))
}

fn parse_json_value(raw: &str, flag_name: &str) -> CliResult<Value> {
    serde_json::from_str::<Value>(raw)
        .map_err(|e| CliError::Message(format!("invalid {flag_name} JSON: {e}")))
}

fn parse_base_status(raw: &str) -> CliResult<BaseStatus> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "todo" | "待办" => Ok(BaseStatus::Todo),
        "in_progress" | "in-progress" | "inprogress" | "进行中" => Ok(BaseStatus::InProgress),
        "review" | "评审中" => Ok(BaseStatus::Review),
        "done" | "已完成" => Ok(BaseStatus::Done),
        other => Err(CliError::Message(format!(
            "unknown base status `{other}`; expected todo|in_progress|review|done"
        ))),
    }
}

fn sniff_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("md" | "markdown") => "text/markdown",
        Some("txt" | "log" | "mmd") => "text/plain",
        Some("json") => "application/json",
        Some("csv") => "text/csv",
        Some("html" | "htm") => "text/html",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("pdf") => "application/pdf",
        Some("docx") => {
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        }
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("pptx") => {
            "application/vnd.openxmlformats-officedocument.presentationml.presentation"
        }
        _ => "application/octet-stream",
    }
}

pub fn run_auth(cmd: AuthCommand) -> CliResult<CommandOutput> {
    match cmd {
        AuthCommand::Login {
            conn,
            email,
            password,
            save,
        } => {
            let (mut client, session_path) = connect_with_session(&conn)?;
            let me = client.login(&email, &password)?;
            if save || conn.session_file.is_some() {
                if let Some(path) = session_path {
                    save_session(&path, client.base_url(), me.token.as_deref())?;
                }
            }
            Ok(CommandOutput::Json(serde_json::to_value(me)?))
        }
        AuthCommand::Register {
            conn,
            email,
            password,
            name,
            save,
        } => {
            let (mut client, session_path) = connect_with_session(&conn)?;
            let me = client.register(&email, &password, name.as_deref())?;
            if save || conn.session_file.is_some() {
                if let Some(path) = session_path {
                    save_session(&path, client.base_url(), me.token.as_deref())?;
                }
            }
            Ok(CommandOutput::Json(serde_json::to_value(me)?))
        }
        AuthCommand::Logout { conn } => {
            let (mut client, session_path) = connect_with_session(&conn)?;
            client.logout()?;
            if let Some(path) = session_path {
                if let Some(sess) = load_saved_session(&path) {
                    if sess.server == client.base_url() {
                        save_session(&path, &sess.server, None)?;
                    }
                }
            }
            Ok(CommandOutput::Json(json!({ "ok": true })))
        }
        AuthCommand::Me { conn } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(client.me()?)?))
        }
        AuthCommand::PatCreate {
            conn,
            name,
            scopes,
            expires_days,
        } => {
            let client = connect(&conn)?;
            let scope_list: Vec<String> = scopes
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let pat = client.create_pat(&name, &scope_list, expires_days)?;
            Ok(CommandOutput::Json(serde_json::to_value(pat)?))
        }
        AuthCommand::PatList { conn } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(client.get_raw("/api/auth/tokens")?))
        }
        AuthCommand::PatRevoke { conn, id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(
                client.delete_raw(&format!("/api/auth/tokens/{id}"))?,
            ))
        }
    }
}

pub fn run_workspace(cmd: WorkspaceCommand) -> CliResult<CommandOutput> {
    match cmd {
        WorkspaceCommand::Snapshot { conn } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.snapshot()?,
            )?))
        }
        WorkspaceCommand::Create { conn, name } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.create_workspace(&name)?,
            )?))
        }
        WorkspaceCommand::Search { conn, query } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(client.search(&query)?))
        }
    }
}

pub fn run_drive(cmd: DriveCommand) -> CliResult<CommandOutput> {
    match cmd {
        DriveCommand::List { conn } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.list_docs()?,
            )?))
        }
        DriveCommand::Get { conn, doc_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.get_doc(doc_id)?,
            )?))
        }
        DriveCommand::Read { conn, doc_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(
                client.get_raw(&format!("/api/docs/{doc_id}/content"))?,
            ))
        }
        DriveCommand::Create {
            conn,
            title,
            kind,
            parent_id,
        } => {
            let client = connect(&conn)?;
            let doc = client.create_doc(&CreateDocRequest {
                title,
                kind,
                parent_id,
            })?;
            Ok(CommandOutput::Json(serde_json::to_value(doc)?))
        }
        DriveCommand::Save {
            conn,
            doc_id,
            markdown,
            file,
        } => {
            let client = connect(&conn)?;
            let body = match (markdown, file) {
                (Some(md), _) => md,
                (None, Some(path)) => fs::read_to_string(&path)?,
                (None, None) => {
                    return Err(CliError::Message(
                        "drive save requires --markdown <text> or --file <path>".to_string(),
                    ));
                }
            };
            let content = client.save_doc_content(doc_id, &body)?;
            Ok(CommandOutput::Json(serde_json::to_value(content)?))
        }
        DriveCommand::Patch { conn, doc_id, json } => {
            let client = connect(&conn)?;
            let patch = parse_json_value(&json, "--json")?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.patch_doc(doc_id, &patch)?,
            )?))
        }
        DriveCommand::Duplicate { conn, doc_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.duplicate_doc(doc_id)?,
            )?))
        }
        DriveCommand::Star { conn, doc_id, off } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.star_doc(doc_id, !off)?,
            )?))
        }
        DriveCommand::Pin { conn, doc_id, off } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.pin_doc(doc_id, !off)?,
            )?))
        }
        DriveCommand::Trash { conn, doc_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.trash_doc(doc_id)?,
            )?))
        }
        DriveCommand::Restore { conn, doc_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.restore_doc(doc_id)?,
            )?))
        }
        DriveCommand::Delete { conn, doc_id } => {
            let client = connect(&conn)?;
            client.delete_doc(doc_id)?;
            Ok(CommandOutput::Json(json!({ "deleted": doc_id })))
        }
        DriveCommand::Comments { conn, doc_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.list_comments(doc_id)?,
            )?))
        }
        DriveCommand::CommentAdd { conn, doc_id, body } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.add_comment(doc_id, &body)?,
            )?))
        }
        DriveCommand::Versions { conn, doc_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.list_versions(doc_id)?,
            )?))
        }
        DriveCommand::VersionCreate {
            conn,
            doc_id,
            title,
        } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.create_version(doc_id, title.as_deref())?,
            )?))
        }
        DriveCommand::VersionRestore { conn, doc_id, seq } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.restore_version(doc_id, seq)?,
            )?))
        }
        DriveCommand::Shares { conn, doc_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.get_shares(doc_id)?,
            )?))
        }
        DriveCommand::SharesSet { conn, doc_id, json } => {
            let client = connect(&conn)?;
            let entries: Vec<ShareEntry> = serde_json::from_str(&json)
                .map_err(|e| CliError::Message(format!("invalid --json ShareEntry array: {e}")))?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.update_shares(doc_id, &entries)?,
            )?))
        }
        DriveCommand::LinkSet {
            conn,
            doc_id,
            enabled,
            access,
            role,
        } => {
            let client = connect(&conn)?;
            let link = ShareLinkInfo {
                enabled,
                token: String::new(),
                access,
                role,
                has_password: false,
                expires_at: None,
            };
            Ok(CommandOutput::Json(serde_json::to_value(
                client.update_share_link(doc_id, &link)?,
            )?))
        }
        DriveCommand::Upload {
            conn,
            doc_id,
            file,
            mime,
        } => {
            let client = connect(&conn)?;
            let bytes = fs::read(&file)?;
            let filename = file
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("upload.bin");
            let resolved_mime = mime.as_deref().unwrap_or_else(|| sniff_mime(&file));
            let meta = client.upload_attachment(doc_id, filename, resolved_mime, &bytes)?;
            Ok(CommandOutput::Json(serde_json::to_value(meta)?))
        }
        DriveCommand::Export {
            conn,
            doc_id,
            format,
            out,
        } => {
            let client = connect(&conn)?;
            let bytes = client.export_doc(doc_id, &format)?;
            if let Some(out_path) = out {
                if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&out_path, &bytes)?;
                return Ok(CommandOutput::Json(json!({
                    "docId": doc_id,
                    "format": format,
                    "out": out_path,
                    "bytes": bytes.len(),
                })));
            }
            match String::from_utf8(bytes) {
                Ok(text) => Ok(CommandOutput::Raw(text)),
                Err(_) => Err(CliError::Message(
                    "binary export format requires --out <path>".to_string(),
                )),
            }
        }
    }
}

pub fn run_wiki(cmd: WikiCommand) -> CliResult<CommandOutput> {
    match cmd {
        WikiCommand::List { conn } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(client.get_raw("/api/wiki/spaces")?))
        }
        WikiCommand::Create {
            conn,
            name,
            description,
        } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.create_wiki_space(&name, &description)?,
            )?))
        }
        WikiCommand::Get { conn, space_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(
                client.get_raw(&format!("/api/wiki/spaces/{space_id}"))?,
            ))
        }
        WikiCommand::Delete { conn, space_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(
                client.delete_raw(&format!("/api/wiki/spaces/{space_id}"))?,
            ))
        }
        WikiCommand::Reverse {
            repo,
            out,
            name,
            max_files,
            state_file,
            auto_accept,
            push,
            space_id,
            conn,
        } => crate::llm_wiki_cmd::run_wiki_reverse(
            &repo,
            out.as_deref(),
            name.as_deref(),
            max_files,
            state_file.as_deref(),
            auto_accept,
            push,
            space_id,
            &conn,
        ),
        WikiCommand::Ingest {
            path,
            wiki_dir,
            title,
            state_file,
        } => crate::llm_wiki_cmd::run_wiki_ingest(
            &path,
            &wiki_dir,
            title.as_deref(),
            state_file.as_deref(),
        ),
        WikiCommand::Query {
            question,
            wiki_dir,
            file_back,
            state_file,
        } => crate::llm_wiki_cmd::run_wiki_query(
            &question,
            &wiki_dir,
            file_back,
            state_file.as_deref(),
        ),
        WikiCommand::Lint {
            wiki_dir,
            repo,
            state_file,
        } => crate::llm_wiki_cmd::run_wiki_lint(
            &wiki_dir,
            repo.as_deref(),
            state_file.as_deref(),
        ),
        WikiCommand::Push {
            wiki_dir,
            space_id,
            name,
            state_file,
            conn,
        } => crate::llm_wiki_cmd::run_wiki_push(
            &wiki_dir,
            space_id,
            name.as_deref(),
            state_file.as_deref(),
            &conn,
        ),
        WikiCommand::Graph {
            wiki_dir,
            repo,
            format,
            focus,
            depth,
            path_from,
            path_to,
            max_nodes,
            out,
        } => crate::llm_wiki_cmd::run_wiki_graph(
            &wiki_dir,
            repo.as_deref(),
            &format,
            focus.as_deref(),
            depth,
            path_from.as_deref(),
            path_to.as_deref(),
            max_nodes,
            out.as_deref(),
        ),
    }
}

pub fn run_ai(cmd: AiCommand) -> CliResult<CommandOutput> {
    match cmd {
        AiCommand::Ask { conn, question } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.ask_workspace(&question)?,
            )?))
        }
    }
}

pub fn run_chat(cmd: ChatCommand) -> CliResult<CommandOutput> {
    match cmd {
        ChatCommand::Channels { conn } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(client.get_raw("/api/channels")?))
        }
        ChatCommand::CreateChannel { conn, name } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(
                client.post_raw("/api/channels", &json!({ "name": name }))?,
            ))
        }
        ChatCommand::Messages { conn, channel_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(
                client.get_raw(&format!("/api/channels/{channel_id}/messages"))?,
            ))
        }
        ChatCommand::Send {
            conn,
            channel_id,
            content,
        } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.send_message(channel_id, &content)?,
            )?))
        }
    }
}

pub fn run_collab(cmd: CollabCommand) -> CliResult<CommandOutput> {
    match cmd {
        CollabCommand::SheetPatch {
            conn,
            doc_id,
            sheet_id,
            cells_json,
        } => {
            let client = connect(&conn)?;
            let cells: Vec<SheetCellPatch> = serde_json::from_str(&cells_json)
                .map_err(|e| CliError::Message(format!("invalid --cells-json array: {e}")))?;
            let wb = client.patch_sheet_cells(
                doc_id,
                &SheetCellsPatchRequest { sheet_id, cells },
            )?;
            Ok(CommandOutput::Json(serde_json::to_value(wb)?))
        }
        CollabCommand::BaseAdd {
            conn,
            doc_id,
            title,
            owner,
            status,
            priority,
            progress,
            due,
            tag,
        } => {
            let client = connect(&conn)?;
            let parsed_status = parse_base_status(&status)?;
            let table = client.create_base_record(
                doc_id,
                &CreateBaseRecordRequest {
                    title,
                    owner,
                    status: parsed_status,
                    priority,
                    progress,
                    due_date: due,
                    module_tag: tag,
                },
            )?;
            Ok(CommandOutput::Json(serde_json::to_value(table)?))
        }
        CollabCommand::BasePatch {
            conn,
            doc_id,
            record_id,
            title,
            status,
            progress,
            done,
        } => {
            let client = connect(&conn)?;
            let parsed_status = status.as_deref().map(parse_base_status).transpose()?;
            let table = client.patch_base_record(
                doc_id,
                record_id,
                &PatchBaseRecordRequest {
                    status: parsed_status,
                    progress,
                    done,
                    title,
                },
            )?;
            Ok(CommandOutput::Json(serde_json::to_value(table)?))
        }
        CollabCommand::BaseDelete {
            conn,
            doc_id,
            record_id,
        } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.delete_base_record(doc_id, record_id)?,
            )?))
        }
        CollabCommand::SlideAdd {
            conn,
            doc_id,
            title,
            subtitle,
            bullets,
        } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.add_slide_page(doc_id, &title, &subtitle, &bullets)?,
            )?))
        }
        CollabCommand::SlidePatch {
            conn,
            doc_id,
            page_id,
            json,
        } => {
            let client = connect(&conn)?;
            let patch = parse_json_value(&json, "--json")?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.patch_slide_page(doc_id, page_id, &patch)?,
            )?))
        }
        CollabCommand::BoardAddNode {
            conn,
            doc_id,
            id,
            label,
            x,
            y,
            w,
            h,
            color,
            kind,
        } => {
            let client = connect(&conn)?;
            let node = BoardNode {
                id,
                label,
                x,
                y,
                w,
                h,
                color_hex: color,
                kind,
            };
            Ok(CommandOutput::Json(serde_json::to_value(
                client.add_board_node(doc_id, &node)?,
            )?))
        }
        CollabCommand::BoardPatch { conn, doc_id, json } => {
            let client = connect(&conn)?;
            let patch = parse_json_value(&json, "--json")?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.patch_board(doc_id, &patch)?,
            )?))
        }
    }
}

pub fn run_admin(cmd: AdminCommand) -> CliResult<CommandOutput> {
    match cmd {
        AdminCommand::Members { conn } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(client.get_raw("/api/org")?))
        }
        AdminCommand::MemberInvite {
            conn,
            email,
            name,
            role,
            department,
        } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.invite_org_member(&email, &name, &role, &department)?,
            )?))
        }
        AdminCommand::MemberUpdate {
            conn,
            member_id,
            json,
        } => {
            let client = connect(&conn)?;
            let patch = parse_json_value(&json, "--json")?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.update_org_member(member_id, &patch)?,
            )?))
        }
        AdminCommand::Audit { conn, limit } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.list_audit_logs(limit)?,
            )?))
        }
        AdminCommand::DlpCheck { conn, text, doc_id } => {
            let client = connect(&conn)?;
            Ok(CommandOutput::Json(serde_json::to_value(
                client.run_dlp_check(&text, doc_id)?,
            )?))
        }
    }
}
