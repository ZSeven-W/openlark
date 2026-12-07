use std::fs;
use std::path::{Path, PathBuf};

use openlark_core::noema::{
    distill_doc_to_candidates, forget_memory, fusion_recall, review_decide, set_write_policy,
    submit_candidate, NoemaCandidate, NoemaCandidateStatus, NoemaDistillOutcome, NoemaMemoryKind,
    NoemaMemoryPack, NoemaMemoryState, NoemaPageIndex, NoemaRecallRequest, NoemaRememberRequest,
    NoemaReviewAction, NoemaReviewOutcome, NoemaScope, NoemaSensitivity, NoemaSubmitOutcome,
    NoemaWritePolicy,
};
use serde_json::{json, Value};

use crate::cli::{NoemaCommand, RemoteConnArgs};
use crate::error::{CliError, CliResult};
use crate::local::CommandOutput;
use crate::workspace_cmd::{connect, resolve_server_and_token};

const DEFAULT_LOCAL_STATE_FILE: &str = ".openlark-noema.json";

fn now_label() -> &'static str {
    "CLI"
}

fn resolve_local_state_path(state_file: Option<&Path>) -> PathBuf {
    if let Some(p) = state_file {
        return p.to_path_buf();
    }
    if let Ok(env_path) = std::env::var("OPENLARK_NOEMA_STATE") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    PathBuf::from(DEFAULT_LOCAL_STATE_FILE)
}

fn load_local_state(path: &Path) -> CliResult<NoemaMemoryState> {
    if !path.exists() {
        return Ok(NoemaMemoryState {
            store_path: path.display().to_string(),
            ..Default::default()
        });
    }
    let raw = fs::read_to_string(path)?;
    let mut state: NoemaMemoryState = serde_json::from_str(&raw)?;
    if state.store_path.trim().is_empty() {
        state.store_path = path.display().to_string();
    }
    Ok(state)
}

fn save_local_state(path: &Path, state: &NoemaMemoryState) -> CliResult<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(state)?)?;
    Ok(())
}

fn use_remote(conn: &RemoteConnArgs, state_file: Option<&Path>) -> bool {
    if state_file.is_some() {
        return false;
    }
    let (server, _, _) = resolve_server_and_token(conn);
    server.is_some()
}

fn parse_scope(raw: &str) -> CliResult<NoemaScope> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "user" | "个人" => Ok(NoemaScope::User),
        "project" | "项目" => Ok(NoemaScope::Project),
        "team" | "团队" => Ok(NoemaScope::Team),
        "org" | "组织" => Ok(NoemaScope::Org),
        other => Err(CliError::Message(format!(
            "unknown scope `{other}`; expected user|project|team|org"
        ))),
    }
}

fn parse_kind(raw: &str) -> CliResult<NoemaMemoryKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "preference" | "偏好" => Ok(NoemaMemoryKind::Preference),
        "decision" | "决策" => Ok(NoemaMemoryKind::Decision),
        "constraint" | "约束" => Ok(NoemaMemoryKind::Constraint),
        "fact" | "事实" => Ok(NoemaMemoryKind::Fact),
        "reference" | "参考" => Ok(NoemaMemoryKind::Reference),
        "workflow" | "流程" => Ok(NoemaMemoryKind::Workflow),
        "warning" | "警示" => Ok(NoemaMemoryKind::Warning),
        "error_fix" | "error-fix" | "errorfix" | "排障" => Ok(NoemaMemoryKind::ErrorFix),
        other => Err(CliError::Message(format!(
            "unknown memory kind `{other}`; expected preference|decision|constraint|fact|reference|workflow|warning|error_fix"
        ))),
    }
}

fn parse_sensitivity(raw: &str) -> CliResult<NoemaSensitivity> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "public" | "公开" => Ok(NoemaSensitivity::Public),
        "internal" | "内部" => Ok(NoemaSensitivity::Internal),
        "confidential" | "机密" => Ok(NoemaSensitivity::Confidential),
        "secret" | "绝密" => Ok(NoemaSensitivity::Secret),
        other => Err(CliError::Message(format!(
            "unknown sensitivity `{other}`; expected public|internal|confidential|secret"
        ))),
    }
}

fn parse_policy(raw: &str) -> CliResult<NoemaWritePolicy> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "review_required" | "review-required" | "review" => Ok(NoemaWritePolicy::ReviewRequired),
        "auto_accept" | "auto-accept" | "auto" => Ok(NoemaWritePolicy::AutoAccept),
        "read_only" | "read-only" | "readonly" => Ok(NoemaWritePolicy::ReadOnly),
        other => Err(CliError::Message(format!(
            "unknown write policy `{other}`; expected review_required|auto_accept|read_only"
        ))),
    }
}

fn parse_tags(raw: &str) -> Vec<String> {
    raw.split([',', '，', ' '])
        .map(|s| s.trim().trim_start_matches('#').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn build_review_action(
    decision: &str,
    body: Option<String>,
    target_id: Option<String>,
    reason: String,
) -> CliResult<NoemaReviewAction> {
    match decision.trim().to_ascii_lowercase().as_str() {
        "accept" => Ok(NoemaReviewAction::Accept),
        "reject" => Ok(NoemaReviewAction::Reject { reason }),
        "edit" => {
            let edited = body
                .filter(|b| !b.trim().is_empty())
                .ok_or_else(|| CliError::Message("--decision edit requires --body <text>".into()))?;
            Ok(NoemaReviewAction::Edit {
                body: edited,
                reason,
            })
        }
        "merge" => {
            let target_memory_id = target_id
                .filter(|t| !t.trim().is_empty())
                .ok_or_else(|| {
                    CliError::Message("--decision merge requires --target-id <memory_id>".into())
                })?;
            Ok(NoemaReviewAction::Merge {
                target_memory_id,
                reason,
            })
        }
        other => Err(CliError::Message(format!(
            "unknown review decision `{other}`; expected accept|reject|edit|merge"
        ))),
    }
}

pub fn run_noema(cmd: NoemaCommand) -> CliResult<CommandOutput> {
    match cmd {
        NoemaCommand::State { conn, state_file } => {
            if use_remote(&conn, state_file.as_deref()) {
                let state = connect(&conn)?.noema_state()?;
                Ok(CommandOutput::Json(serde_json::to_value(state)?))
            } else {
                let path = resolve_local_state_path(state_file.as_deref());
                let state = load_local_state(&path)?;
                Ok(CommandOutput::Json(serde_json::to_value(state)?))
            }
        }
        NoemaCommand::Remember {
            conn,
            state_file,
            text,
            kind,
            scope,
            sensitivity,
            tags,
            doc_id,
            doc_title,
        } => {
            let req = NoemaRememberRequest {
                text,
                scope: parse_scope(&scope)?,
                kind: parse_kind(&kind)?,
                sensitivity: parse_sensitivity(&sensitivity)?,
                tags: parse_tags(&tags),
                entities: Vec::new(),
                source_doc_id: doc_id,
                source_doc_title: doc_title,
                wiki_space_id: None,
                confidence: 0.92,
                importance: 0.72,
            };
            if use_remote(&conn, state_file.as_deref()) {
                let outcome: NoemaSubmitOutcome = connect(&conn)?.noema_remember(&req)?;
                Ok(CommandOutput::Json(serde_json::to_value(outcome)?))
            } else {
                let path = resolve_local_state_path(state_file.as_deref());
                let mut state = load_local_state(&path)?;
                let outcome = submit_candidate(&mut state, req, "cli", now_label());
                save_local_state(&path, &state)?;
                Ok(CommandOutput::Json(serde_json::to_value(outcome)?))
            }
        }
        NoemaCommand::ReviewList { conn, state_file } => {
            let state = if use_remote(&conn, state_file.as_deref()) {
                connect(&conn)?.noema_state()?
            } else {
                let path = resolve_local_state_path(state_file.as_deref());
                load_local_state(&path)?
            };
            let pending: Vec<NoemaCandidate> = state
                .candidates
                .into_iter()
                .filter(|c| c.status == NoemaCandidateStatus::Pending)
                .collect();
            Ok(CommandOutput::Json(serde_json::to_value(pending)?))
        }
        NoemaCommand::Review {
            conn,
            state_file,
            candidate_id,
            decision,
            body,
            target_id,
            reason,
        } => {
            let action = build_review_action(&decision, body, target_id, reason)?;
            if use_remote(&conn, state_file.as_deref()) {
                let outcome: NoemaReviewOutcome =
                    connect(&conn)?.noema_review(&candidate_id, &action)?;
                Ok(CommandOutput::Json(serde_json::to_value(outcome)?))
            } else {
                let path = resolve_local_state_path(state_file.as_deref());
                let mut state = load_local_state(&path)?;
                let outcome =
                    review_decide(&mut state, &candidate_id, action, "cli", now_label())
                        .map_err(CliError::Message)?;
                save_local_state(&path, &state)?;
                Ok(CommandOutput::Json(serde_json::to_value(outcome)?))
            }
        }
        NoemaCommand::Recall {
            conn,
            state_file,
            query,
            limit,
            budget_tokens,
        } => {
            if use_remote(&conn, state_file.as_deref()) {
                let pack: NoemaMemoryPack = connect(&conn)?.noema_recall(&NoemaRecallRequest {
                    query,
                    budget_tokens,
                    limit,
                })?;
                Ok(CommandOutput::Json(serde_json::to_value(pack)?))
            } else {
                let path = resolve_local_state_path(state_file.as_deref());
                let state = load_local_state(&path)?;
                let pack = fusion_recall(&state, &query, budget_tokens, limit);
                Ok(CommandOutput::Json(serde_json::to_value(pack)?))
            }
        }
        NoemaCommand::Catalog {
            conn,
            state_file,
            markdown,
        } => {
            let index: NoemaPageIndex = if use_remote(&conn, state_file.as_deref()) {
                connect(&conn)?.noema_catalog()?
            } else {
                let path = resolve_local_state_path(state_file.as_deref());
                let state = load_local_state(&path)?;
                let active: Vec<_> = state.active_memories().into_iter().cloned().collect();
                NoemaPageIndex::build(&active)
            };
            if markdown {
                Ok(CommandOutput::Raw(index.to_markdown()))
            } else {
                Ok(CommandOutput::Json(serde_json::to_value(index)?))
            }
        }
        NoemaCommand::Distill {
            conn,
            state_file,
            doc_id,
            file,
            title,
        } => {
            if use_remote(&conn, state_file.as_deref()) {
                if let Some(id) = doc_id {
                    let outcome: NoemaDistillOutcome = connect(&conn)?.noema_distill_doc(id)?;
                    return Ok(CommandOutput::Json(serde_json::to_value(outcome)?));
                }
                if file.is_none() {
                    return Err(CliError::Message(
                        "remote noema distill requires --doc-id <id> (or --state-file with --file <path>)"
                            .to_string(),
                    ));
                }
            }
            let file_path = file.ok_or_else(|| {
                CliError::Message(
                    "offline noema distill requires --file <path> (or --server with --doc-id <id>)"
                        .to_string(),
                )
            })?;
            let markdown = fs::read_to_string(&file_path)?;
            let doc_title = title.unwrap_or_else(|| {
                file_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Untitled")
                    .to_string()
            });
            let path = resolve_local_state_path(state_file.as_deref());
            let mut state = load_local_state(&path)?;
            let outcome = distill_doc_to_candidates(
                &mut state,
                doc_id.unwrap_or(0),
                &doc_title,
                &markdown,
                None,
                "cli",
                now_label(),
            );
            save_local_state(&path, &state)?;
            Ok(CommandOutput::Json(serde_json::to_value(outcome)?))
        }
        NoemaCommand::Forget {
            conn,
            state_file,
            memory_id,
            hard,
        } => {
            if use_remote(&conn, state_file.as_deref()) {
                let val = connect(&conn)?.noema_forget(&memory_id, hard)?;
                Ok(CommandOutput::Json(val))
            } else {
                let path = resolve_local_state_path(state_file.as_deref());
                let mut state = load_local_state(&path)?;
                let mode = forget_memory(&mut state, &memory_id, hard, "cli", now_label())
                    .map_err(CliError::Message)?;
                save_local_state(&path, &state)?;
                Ok(CommandOutput::Json(json!({
                    "memoryId": memory_id,
                    "mode": mode,
                })))
            }
        }
        NoemaCommand::Policy {
            conn,
            state_file,
            policy,
        } => {
            let parsed = parse_policy(&policy)?;
            if use_remote(&conn, state_file.as_deref()) {
                let state = connect(&conn)?.noema_set_policy(parsed)?;
                Ok(CommandOutput::Json(serde_json::to_value(state)?))
            } else {
                let path = resolve_local_state_path(state_file.as_deref());
                let mut state = load_local_state(&path)?;
                set_write_policy(&mut state, parsed, "cli", now_label());
                save_local_state(&path, &state)?;
                Ok(CommandOutput::Json(serde_json::to_value(state)?))
            }
        }
    }
}

pub fn list_noema_mcp_tools() -> Vec<Value> {
    let state_prop = json!({
        "type": "string",
        "description": "Optional path to local Noema memory JSON state file (defaults to OPENLARK_NOEMA_STATE or .openlark-noema.json)."
    });
    vec![
        json!({
            "name": "noema_remember",
            "description": "Submit a candidate memory into Noema Hippocampus/Cortex with secret gate protection.",
            "inputSchema": {
                "type": "object",
                "required": ["text"],
                "properties": {
                    "text": { "type": "string" },
                    "scope": { "type": "string", "enum": ["user", "project", "team", "org"] },
                    "kind": { "type": "string", "enum": ["preference", "decision", "constraint", "fact", "reference", "workflow", "warning", "error_fix"] },
                    "sensitivity": { "type": "string", "enum": ["public", "internal", "confidential", "secret"] },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "docId": { "type": "number" },
                    "docTitle": { "type": "string" },
                    "statePath": state_prop
                }
            }
        }),
        json!({
            "name": "noema_recall",
            "description": "Run Noema 3-source Reciprocal Rank Fusion recall (BM25 + PageIndex + Graph) with token budget.",
            "inputSchema": {
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "number" },
                    "budgetTokens": { "type": "number" },
                    "statePath": state_prop
                }
            }
        }),
        json!({
            "name": "noema_review_list",
            "description": "List pending candidates waiting in Noema Hippocampus review queue.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "statePath": state_prop
                }
            }
        }),
        json!({
            "name": "noema_review_decide",
            "description": "Accept, reject, edit, or merge a pending Noema Hippocampus candidate.",
            "inputSchema": {
                "type": "object",
                "required": ["candidateId", "decision"],
                "properties": {
                    "candidateId": { "type": "string" },
                    "decision": { "type": "string", "enum": ["accept", "reject", "edit", "merge"] },
                    "body": { "type": "string" },
                    "targetMemoryId": { "type": "string" },
                    "reason": { "type": "string" },
                    "statePath": state_prop
                }
            }
        }),
        json!({
            "name": "noema_catalog",
            "description": "Build the Noema PageIndex LLM-Wiki catalog across active Cortex memories.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "markdown": { "type": "boolean" },
                    "statePath": state_prop
                }
            }
        }),
        json!({
            "name": "noema_distill_file",
            "description": "Distill a local Markdown or text document into Noema Hippocampus candidates.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "title": { "type": "string" },
                    "docId": { "type": "number" },
                    "statePath": state_prop
                }
            }
        }),
    ]
}

pub fn try_dispatch_noema_mcp_tool(name: &str, args: &Value) -> Option<Result<Value, String>> {
    let state_path_arg = args.get("statePath").and_then(Value::as_str).map(Path::new);
    let state_path = resolve_local_state_path(state_path_arg);

    match name {
        "noema_remember" => Some((|| {
            let text = args
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `text`".to_string())?
                .to_string();
            let scope = args
                .get("scope")
                .and_then(Value::as_str)
                .map(parse_scope)
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or(NoemaScope::Project);
            let kind = args
                .get("kind")
                .and_then(Value::as_str)
                .map(parse_kind)
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or(NoemaMemoryKind::Fact);
            let sensitivity = args
                .get("sensitivity")
                .and_then(Value::as_str)
                .map(parse_sensitivity)
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or(NoemaSensitivity::Internal);
            let tags: Vec<String> = args
                .get("tags")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let req = NoemaRememberRequest {
                text,
                scope,
                kind,
                sensitivity,
                tags,
                entities: Vec::new(),
                source_doc_id: args.get("docId").and_then(Value::as_u64),
                source_doc_title: args
                    .get("docTitle")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                wiki_space_id: None,
                confidence: 0.92,
                importance: 0.72,
            };
            let mut state = load_local_state(&state_path).map_err(|e| e.to_string())?;
            let outcome = submit_candidate(&mut state, req, "mcp", now_label());
            save_local_state(&state_path, &state).map_err(|e| e.to_string())?;
            serde_json::to_value(outcome).map_err(|e| e.to_string())
        })()),
        "noema_recall" => Some((|| {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `query`".to_string())?;
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8) as usize;
            let budget = args
                .get("budgetTokens")
                .and_then(Value::as_u64)
                .unwrap_or(1200) as usize;
            let state = load_local_state(&state_path).map_err(|e| e.to_string())?;
            let pack = fusion_recall(&state, query, budget, limit);
            serde_json::to_value(pack).map_err(|e| e.to_string())
        })()),
        "noema_review_list" => Some((|| {
            let state = load_local_state(&state_path).map_err(|e| e.to_string())?;
            let pending: Vec<NoemaCandidate> = state
                .candidates
                .into_iter()
                .filter(|c| c.status == NoemaCandidateStatus::Pending)
                .collect();
            Ok(json!({ "candidates": pending }))
        })()),
        "noema_review_decide" => Some((|| {
            let candidate_id = args
                .get("candidateId")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `candidateId`".to_string())?;
            let decision = args
                .get("decision")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `decision`".to_string())?;
            let body = args
                .get("body")
                .and_then(Value::as_str)
                .map(str::to_string);
            let target_id = args
                .get("targetMemoryId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let reason = args
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let action =
                build_review_action(decision, body, target_id, reason).map_err(|e| e.to_string())?;
            let mut state = load_local_state(&state_path).map_err(|e| e.to_string())?;
            let outcome = review_decide(&mut state, candidate_id, action, "mcp", now_label())?;
            save_local_state(&state_path, &state).map_err(|e| e.to_string())?;
            serde_json::to_value(outcome).map_err(|e| e.to_string())
        })()),
        "noema_catalog" => Some((|| {
            let state = load_local_state(&state_path).map_err(|e| e.to_string())?;
            let active: Vec<_> = state.active_memories().into_iter().cloned().collect();
            let index = NoemaPageIndex::build(&active);
            if args.get("markdown").and_then(Value::as_bool) == Some(true) {
                Ok(json!({ "markdown": index.to_markdown(), "pages": index.pages }))
            } else {
                serde_json::to_value(index).map_err(|e| e.to_string())
            }
        })()),
        "noema_distill_file" => Some((|| {
            let file_path = args
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `path`".to_string())?;
            let markdown = fs::read_to_string(file_path).map_err(|e| e.to_string())?;
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    Path::new(file_path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Untitled")
                        .to_string()
                });
            let doc_id = args.get("docId").and_then(Value::as_u64).unwrap_or(0);
            let mut state = load_local_state(&state_path).map_err(|e| e.to_string())?;
            let outcome = distill_doc_to_candidates(
                &mut state,
                doc_id,
                &title,
                &markdown,
                None,
                "mcp",
                now_label(),
            );
            save_local_state(&state_path, &state).map_err(|e| e.to_string())?;
            serde_json::to_value(outcome).map_err(|e| e.to_string())
        })()),
        _ => None,
    }
}
