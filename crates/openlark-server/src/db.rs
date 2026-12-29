use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use openlark_core::model::*;
use openlark_core::openpencil::{DesignRecord, DesignSummary, DesignVersionSummary};
use openlark_core::seed::default_snapshot;
use rusqlite::types::{Value as SqlValue, ValueRef};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tar::{Archive, Builder, Header};
use uuid::Uuid;

use crate::security::{
    derive_server_key, hash_password, sha256_hex, DlpRule, DEFAULT_PBKDF2_ITERATIONS,
};

#[path = "migration/db_export.rs"]
mod db_export;

pub const BACKUP_FORMAT_VERSION: u32 = 1;
const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;
pub const DEFAULT_STORAGE_QUOTA_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB

#[derive(Debug, Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
    pub db_path: Option<PathBuf>,
    pub blobs_dir: Option<PathBuf>,
    pub server_key: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRecord {
    pub user: User,
    pub password_hash: String,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgDepartment {
    pub id: u64,
    pub workspace_id: u64,
    pub name: String,
    pub parent_id: Option<u64>,
    pub member_ids: Vec<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgGroup {
    pub id: u64,
    pub workspace_id: u64,
    pub name: String,
    pub description: String,
    pub member_ids: Vec<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgInvitation {
    pub id: u64,
    pub workspace_id: u64,
    pub email: String,
    pub name: String,
    pub role: String,
    pub department: String,
    pub status: String,
    pub invited_by: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredAttachment {
    pub meta: AttachmentMeta,
    pub workspace_id: u64,
    pub blob_key: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredDocOp {
    pub doc_id: u64,
    pub seq: u64,
    pub author_id: u64,
    pub op_bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableManifest {
    pub name: String,
    pub row_count: u64,
    pub entry: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub version: u32,
    pub created_at: String,
    pub tables: Vec<TableManifest>,
    pub blob_count: usize,
    pub sha256: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct StoredHarnessConfig {
    pub workspace_id: u64,
    pub base_url: String,
    pub model: String,
    pub api_key_enc: Option<String>,
    pub api_key_masked: Option<String>,
    pub temperature: f32,
    pub system_prompt: String,
    pub updated_by: u64,
    pub updated_at: String,
}

impl Db {
    pub fn open_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| format!("sqlite memory open: {e}"))?;
        let key = derive_server_key(std::env::var("OPENLARK_SECRET_KEY").ok().as_deref(), Some("mem"));
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path: None,
            blobs_dir: None,
            server_key: key,
        };
        db.init_pragmas_and_schema()?;
        db.seed_if_empty(None)?;
        Ok(db)
    }

    /// Opens persistence from either a directory (`--data-dir`) or file (`--data-file`).
    pub fn open_path(path: &Path) -> Result<Self, String> {
        Self::open_disk(path,true)
    }

    /// Migration uses a fresh private directory. Never insert demo users or passwords.
    pub(crate) fn for_import(path:&Path)->Result<Self,String>{
        if !path.is_dir() || path.join("openlark.db").exists() {return Err("expected a fresh import directory".into())}
        Self::open_disk(path,false)
    }

    fn open_disk(path:&Path,initialize:bool)->Result<Self,String>{
        let is_dir_hint = path.is_dir()
            || path
                .extension()
                .and_then(|e| e.to_str())
                .map(|ext| !matches!(ext.to_ascii_lowercase().as_str(), "db" | "sqlite" | "sqlite3" | "json"))
                .unwrap_or(true);

        let (db_path, blobs_dir, legacy_json) = if is_dir_hint {
            fs::create_dir_all(path).map_err(|e| format!("create data-dir: {e}"))?;
            (
                path.join("openlark.db"),
                path.join("blobs"),
                None,
            )
        } else {
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            fs::create_dir_all(parent).map_err(|e| format!("create data-file parent: {e}"))?;
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "json" {
                let db_p = path.with_extension("db");
                let legacy = if path.exists() {
                    Some(path.to_path_buf())
                } else {
                    None
                };
                (db_p, parent.join("blobs"), legacy)
            } else {
                (path.to_path_buf(), parent.join("blobs"), None)
            }
        };

        fs::create_dir_all(&blobs_dir).map_err(|e| format!("create blobs dir: {e}"))?;
        let conn = Connection::open(&db_path).map_err(|e| format!("sqlite open {}: {e}", db_path.display()))?;
        let env_secret = std::env::var("OPENLARK_SECRET_KEY").ok();
        let temp_key = derive_server_key(env_secret.as_deref(), Some(&db_path.to_string_lossy()));

        let mut db = Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path: Some(db_path),
            blobs_dir: Some(blobs_dir),
            server_key: temp_key,
        };
        db.init_pragmas_and_schema()?;

        // Persist/load stable server key in kv_meta when env secret is absent
        if env_secret.as_deref().unwrap_or("").trim().is_empty() {
            if let Some(hex_key) = db.get_meta("server_key_hex")? {
                if let Ok(bytes) = hex::decode(hex_key) {
                    if bytes.len() == 32 {
                        let mut arr = [0u8; 32];
                        arr.copy_from_slice(&bytes);
                        db.server_key = arr;
                    }
                }
            } else {
                db.set_meta("server_key_hex", &hex::encode(db.server_key))?;
            }
        }

        let legacy_snap = legacy_json
            .as_ref()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<WorkspaceSnapshot>(&s).ok());
        if initialize {db.seed_if_empty(legacy_snap)?;}
        Ok(db)
    }

    pub fn ping(&self) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
            .map(|_| ())
            .map_err(|e| format!("sqlite ping failed: {e}"))
    }

    fn init_pragmas_and_schema(&self) -> Result<(), String> {
        let mut guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute_batch(
                r#"
                PRAGMA journal_mode = WAL;
                PRAGMA synchronous = NORMAL;
                PRAGMA busy_timeout = 5000;
                PRAGMA foreign_keys = OFF;

                CREATE TABLE IF NOT EXISTS kv_meta (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS users (
                    id INTEGER PRIMARY KEY,
                    email TEXT UNIQUE NOT NULL,
                    name TEXT NOT NULL,
                    title TEXT NOT NULL,
                    department TEXT NOT NULL,
                    initials TEXT NOT NULL,
                    password_hash TEXT NOT NULL,
                    role TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS sessions (
                    token_hash TEXT PRIMARY KEY,
                    user_id INTEGER NOT NULL,
                    device TEXT NOT NULL,
                    ip TEXT NOT NULL,
                    user_agent TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    last_seen_at TEXT NOT NULL,
                    expires_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS personal_access_tokens (
                    id INTEGER PRIMARY KEY,
                    user_id INTEGER NOT NULL,
                    name TEXT NOT NULL,
                    prefix TEXT NOT NULL,
                    token_hash TEXT UNIQUE NOT NULL,
                    scopes_json TEXT NOT NULL,
                    expires_at TEXT,
                    last_used_at TEXT,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS user_mfa (
                    user_id INTEGER PRIMARY KEY,
                    enabled INTEGER NOT NULL,
                    secret_enc TEXT NOT NULL,
                    recovery_codes_json TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS mfa_challenges (
                    token_hash TEXT PRIMARY KEY,
                    user_id INTEGER NOT NULL,
                    expires_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS workspaces (
                    id INTEGER PRIMARY KEY,
                    name TEXT NOT NULL,
                    owner_id INTEGER NOT NULL,
                    members_json TEXT NOT NULL DEFAULT '[]'
                );

                CREATE TABLE IF NOT EXISTS org_departments (
                    id INTEGER PRIMARY KEY,
                    workspace_id INTEGER NOT NULL,
                    name TEXT NOT NULL,
                    parent_id INTEGER,
                    member_ids_json TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS org_groups (
                    id INTEGER PRIMARY KEY,
                    workspace_id INTEGER NOT NULL,
                    name TEXT NOT NULL,
                    description TEXT NOT NULL,
                    member_ids_json TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS org_invitations (
                    id INTEGER PRIMARY KEY,
                    workspace_id INTEGER NOT NULL,
                    email TEXT NOT NULL,
                    name TEXT NOT NULL,
                    role TEXT NOT NULL,
                    department TEXT NOT NULL,
                    status TEXT NOT NULL,
                    invited_by INTEGER NOT NULL,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS security_policies (
                    workspace_id INTEGER PRIMARY KEY,
                    policy_json TEXT NOT NULL,
                    dlp_rules_json TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS audit_logs (
                    id INTEGER PRIMARY KEY,
                    workspace_id INTEGER NOT NULL,
                    actor_id INTEGER NOT NULL,
                    actor_name TEXT NOT NULL,
                    action TEXT NOT NULL,
                    resource_type TEXT NOT NULL,
                    resource_id TEXT NOT NULL,
                    detail TEXT NOT NULL,
                    ip TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS webhooks (
                    id INTEGER PRIMARY KEY,
                    workspace_id INTEGER NOT NULL,
                    name TEXT NOT NULL,
                    url TEXT NOT NULL,
                    events_json TEXT NOT NULL,
                    enabled INTEGER NOT NULL,
                    secret TEXT,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS webhook_deliveries (
                    id INTEGER PRIMARY KEY,
                    webhook_id INTEGER NOT NULL,
                    event TEXT NOT NULL,
                    status_code INTEGER NOT NULL,
                    success INTEGER NOT NULL,
                    latency_ms INTEGER NOT NULL,
                    delivered_at TEXT NOT NULL,
                    error TEXT
                );

                CREATE TABLE IF NOT EXISTS notification_channels (
                    id INTEGER PRIMARY KEY,
                    workspace_id INTEGER NOT NULL,
                    kind TEXT NOT NULL,
                    name TEXT NOT NULL,
                    target TEXT NOT NULL,
                    enabled INTEGER NOT NULL,
                    events_json TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS doc_meta (
                    id INTEGER PRIMARY KEY,
                    workspace_id INTEGER NOT NULL,
                    parent_id INTEGER,
                    title TEXT NOT NULL,
                    icon TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    creator_name TEXT NOT NULL,
                    location TEXT NOT NULL,
                    starred INTEGER NOT NULL,
                    pinned INTEGER NOT NULL,
                    trashed INTEGER NOT NULL,
                    deleted_at TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    cover_json TEXT,
                    doc_refs_json TEXT
                );

                CREATE TABLE IF NOT EXISTS doc_contents (
                    doc_id INTEGER PRIMARY KEY,
                    markdown TEXT NOT NULL,
                    callout TEXT,
                    revision INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS doc_ops (
                    doc_id INTEGER NOT NULL,
                    seq INTEGER NOT NULL,
                    author_id INTEGER NOT NULL,
                    op_bytes BLOB NOT NULL,
                    created_at TEXT NOT NULL,
                    PRIMARY KEY (doc_id, seq)
                );

                CREATE TABLE IF NOT EXISTS doc_snapshots (
                    doc_id INTEGER NOT NULL,
                    seq INTEGER NOT NULL,
                    state_bytes BLOB NOT NULL,
                    created_at TEXT NOT NULL,
                    PRIMARY KEY (doc_id, seq)
                );

                CREATE TABLE IF NOT EXISTS doc_heads (
                    doc_id INTEGER PRIMARY KEY,
                    head_seq INTEGER NOT NULL,
                    history_epoch INTEGER NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS doc_version_entries (
                    id INTEGER PRIMARY KEY,
                    doc_id INTEGER NOT NULL,
                    seq INTEGER NOT NULL,
                    title TEXT NOT NULL,
                    label TEXT NOT NULL,
                    author_name TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    markdown TEXT NOT NULL,
                    snapshot_bytes BLOB,
                    trashed INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS doc_shares (
                    id INTEGER PRIMARY KEY,
                    doc_id INTEGER NOT NULL,
                    subject_type TEXT NOT NULL,
                    subject_id INTEGER NOT NULL,
                    subject_name TEXT NOT NULL,
                    email TEXT NOT NULL,
                    role TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS doc_link_passwords (
                    doc_id INTEGER PRIMARY KEY,
                    link_json TEXT NOT NULL,
                    password_hash TEXT
                );

                CREATE TABLE IF NOT EXISTS doc_suggestions (
                    id INTEGER PRIMARY KEY,
                    doc_id INTEGER NOT NULL,
                    author_name TEXT NOT NULL,
                    block_id TEXT NOT NULL,
                    original_text TEXT NOT NULL,
                    suggested_text TEXT NOT NULL,
                    note TEXT NOT NULL,
                    status TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS synced_blocks (
                    id TEXT PRIMARY KEY,
                    doc_id INTEGER NOT NULL,
                    title TEXT NOT NULL,
                    markdown TEXT NOT NULL,
                    revision INTEGER NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS doc_reactions (
                    doc_id INTEGER NOT NULL,
                    user_id INTEGER NOT NULL,
                    emoji TEXT NOT NULL,
                    PRIMARY KEY (doc_id, user_id, emoji)
                );

                CREATE TABLE IF NOT EXISTS comments (
                    id INTEGER PRIMARY KEY,
                    target_type TEXT NOT NULL,
                    target_id INTEGER NOT NULL,
                    sub_id INTEGER NOT NULL DEFAULT 0,
                    author_name TEXT NOT NULL,
                    body TEXT NOT NULL,
                    resolved INTEGER NOT NULL DEFAULT 0,
                    reactions_json TEXT NOT NULL DEFAULT '[]',
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS attachments (
                    id INTEGER PRIMARY KEY,
                    doc_id INTEGER NOT NULL,
                    workspace_id INTEGER NOT NULL DEFAULT 1,
                    name TEXT NOT NULL,
                    mime TEXT NOT NULL,
                    size INTEGER NOT NULL,
                    blob_key TEXT NOT NULL,
                    sha256 TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS attachment_text_index (
                    attachment_id INTEGER PRIMARY KEY,
                    doc_id INTEGER NOT NULL,
                    name TEXT NOT NULL,
                    extracted_text TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS wiki_spaces (
                    id INTEGER PRIMARY KEY,
                    workspace_id INTEGER NOT NULL DEFAULT 1,
                    name TEXT NOT NULL,
                    description TEXT NOT NULL,
                    doc_count INTEGER NOT NULL,
                    member_count INTEGER NOT NULL,
                    updated_at TEXT NOT NULL,
                    nodes_json TEXT NOT NULL DEFAULT '[]'
                );

                CREATE TABLE IF NOT EXISTS wiki_grants (
                    space_id INTEGER NOT NULL,
                    subject_type TEXT NOT NULL,
                    subject_id INTEGER NOT NULL,
                    role TEXT NOT NULL,
                    PRIMARY KEY (space_id, subject_type, subject_id)
                );

                CREATE TABLE IF NOT EXISTS sheets (
                    doc_id INTEGER PRIMARY KEY,
                    title TEXT NOT NULL,
                    revision INTEGER NOT NULL,
                    data_json TEXT NOT NULL,
                    defined_names_json TEXT NOT NULL DEFAULT '[]',
                    versions_json TEXT NOT NULL DEFAULT '[]',
                    history_json TEXT NOT NULL DEFAULT '[]'
                );

                CREATE TABLE IF NOT EXISTS bases (
                    doc_id INTEGER PRIMARY KEY,
                    name TEXT NOT NULL,
                    revision INTEGER NOT NULL,
                    data_json TEXT NOT NULL,
                    views_json TEXT NOT NULL DEFAULT '[]',
                    fields_json TEXT NOT NULL DEFAULT '[]',
                    dashboards_json TEXT NOT NULL DEFAULT '[]',
                    automations_json TEXT NOT NULL DEFAULT '[]',
                    forms_json TEXT NOT NULL DEFAULT '{}'
                );

                CREATE TABLE IF NOT EXISTS slides (
                    doc_id INTEGER PRIMARY KEY,
                    title TEXT NOT NULL,
                    revision INTEGER NOT NULL,
                    data_json TEXT NOT NULL,
                    versions_json TEXT NOT NULL DEFAULT '[]'
                );

                CREATE TABLE IF NOT EXISTS boards (
                    doc_id INTEGER PRIMARY KEY,
                    title TEXT NOT NULL,
                    revision INTEGER NOT NULL,
                    data_json TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS surveys (
                    id INTEGER PRIMARY KEY,
                    doc_id INTEGER NOT NULL,
                    title TEXT NOT NULL,
                    description TEXT NOT NULL,
                    status TEXT NOT NULL,
                    questions_json TEXT NOT NULL,
                    public_token TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS survey_responses (
                    id INTEGER PRIMARY KEY,
                    survey_id INTEGER NOT NULL,
                    respondent TEXT NOT NULL,
                    answers_json TEXT NOT NULL,
                    submitted_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS channels (
                    id INTEGER PRIMARY KEY,
                    name TEXT NOT NULL,
                    topic TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    unread INTEGER NOT NULL,
                    member_count INTEGER NOT NULL,
                    last_message_preview TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS messages (
                    id INTEGER PRIMARY KEY,
                    channel_id INTEGER NOT NULL,
                    sender_id INTEGER NOT NULL,
                    sender_name TEXT NOT NULL,
                    sender_initials TEXT NOT NULL,
                    content TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    linked_doc_id INTEGER
                );

                CREATE TABLE IF NOT EXISTS notifications (
                    id INTEGER PRIMARY KEY,
                    user_id INTEGER NOT NULL DEFAULT 1,
                    title TEXT NOT NULL,
                    body TEXT NOT NULL,
                    read INTEGER NOT NULL,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS project_state (
                    id INTEGER PRIMARY KEY,
                    state_json TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS noema_state (
                    id INTEGER PRIMARY KEY,
                    state_json TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS ai_turns (
                    id INTEGER PRIMARY KEY,
                    user_id INTEGER NOT NULL DEFAULT 1,
                    role TEXT NOT NULL,
                    content TEXT NOT NULL,
                    citations_json TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS user_extras (
                    user_id INTEGER PRIMARY KEY,
                    ai_settings_json TEXT NOT NULL DEFAULT '{}',
                    templates_json TEXT NOT NULL DEFAULT '[]',
                    visit_history_json TEXT NOT NULL DEFAULT '[]',
                    passkeys_json TEXT NOT NULL DEFAULT '[]'
                );

                CREATE TABLE IF NOT EXISTS conditional_ops (
                    request_id TEXT PRIMARY KEY,
                    doc_id INTEGER NOT NULL,
                    status TEXT NOT NULL,
                    result_json TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS blob_fallback (
                    blob_key TEXT PRIMARY KEY,
                    data BLOB NOT NULL
                );

                CREATE TABLE IF NOT EXISTS iam_configs (
                    kind TEXT PRIMARY KEY,
                    config_json TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS oidc_states (
                    state TEXT PRIMARY KEY,
                    nonce TEXT NOT NULL,
                    redirect_uri TEXT NOT NULL,
                    expires_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS scim_users_meta (
                    user_id INTEGER PRIMARY KEY,
                    external_id TEXT,
                    user_name TEXT UNIQUE NOT NULL,
                    active INTEGER NOT NULL DEFAULT 1,
                    given_name TEXT,
                    family_name TEXT,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS scim_groups (
                    id TEXT PRIMARY KEY,
                    external_id TEXT,
                    display_name TEXT NOT NULL,
                    members_json TEXT NOT NULL DEFAULT '[]',
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS webauthn_credentials (
                    credential_id TEXT PRIMARY KEY,
                    user_id INTEGER NOT NULL,
                    name TEXT NOT NULL,
                    public_key_b64 TEXT NOT NULL,
                    sign_count INTEGER NOT NULL DEFAULT 0,
                    transports_json TEXT NOT NULL DEFAULT '[]',
                    created_at TEXT NOT NULL,
                    last_used_at TEXT
                );

                CREATE TABLE IF NOT EXISTS webauthn_challenges (
                    challenge_id TEXT PRIMARY KEY,
                    challenge TEXT NOT NULL,
                    user_id INTEGER,
                    kind TEXT NOT NULL,
                    expires_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS directory_sync_runs (
                    id INTEGER PRIMARY KEY,
                    provider TEXT NOT NULL,
                    dry_run INTEGER NOT NULL,
                    status TEXT NOT NULL,
                    users_created INTEGER NOT NULL,
                    users_updated INTEGER NOT NULL,
                    users_deactivated INTEGER NOT NULL,
                    groups_synced INTEGER NOT NULL,
                    summary TEXT NOT NULL,
                    details_json TEXT NOT NULL,
                    started_at TEXT NOT NULL,
                    finished_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS password_reset_tokens (
                    token_hash TEXT PRIMARY KEY,
                    user_id INTEGER NOT NULL,
                    email TEXT NOT NULL,
                    expires_at INTEGER NOT NULL,
                    used INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS smtp_outbox (
                    id INTEGER PRIMARY KEY,
                    to_email TEXT NOT NULL,
                    subject TEXT NOT NULL,
                    body TEXT NOT NULL,
                    transport TEXT NOT NULL,
                    status TEXT NOT NULL,
                    error TEXT,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS job_runs (
                    id INTEGER PRIMARY KEY,
                    job_name TEXT NOT NULL,
                    status TEXT NOT NULL,
                    items_processed INTEGER NOT NULL,
                    details_json TEXT NOT NULL,
                    started_at TEXT NOT NULL,
                    finished_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS base_automation_logs (
                    id INTEGER PRIMARY KEY,
                    base_id INTEGER NOT NULL,
                    rule_id TEXT NOT NULL,
                    rule_name TEXT NOT NULL,
                    trigger_type TEXT NOT NULL,
                    status TEXT NOT NULL,
                    matched_records INTEGER NOT NULL,
                    detail TEXT NOT NULL,
                    executed_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS designs (
                    id INTEGER PRIMARY KEY,
                    workspace_id INTEGER NOT NULL,
                    owner_id INTEGER NOT NULL,
                    title TEXT NOT NULL,
                    op_json TEXT NOT NULL,
                    text_index TEXT NOT NULL DEFAULT '',
                    version INTEGER NOT NULL DEFAULT 1,
                    page_count INTEGER NOT NULL DEFAULT 1,
                    node_count INTEGER NOT NULL DEFAULT 0,
                    created_by TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS design_versions (
                    id INTEGER PRIMARY KEY,
                    design_id INTEGER NOT NULL,
                    version INTEGER NOT NULL,
                    title TEXT NOT NULL,
                    op_json TEXT NOT NULL,
                    author_name TEXT NOT NULL,
                    summary TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    UNIQUE(design_id, version)
                );

                CREATE TABLE IF NOT EXISTS design_doc_refs (
                    design_id INTEGER NOT NULL,
                    doc_id INTEGER NOT NULL,
                    updated_at TEXT NOT NULL,
                    PRIMARY KEY (design_id, doc_id)
                );

                CREATE TABLE IF NOT EXISTS ai_harness_configs (
                    workspace_id INTEGER PRIMARY KEY,
                    base_url TEXT NOT NULL,
                    model TEXT NOT NULL,
                    api_key_enc TEXT,
                    api_key_masked TEXT,
                    temperature REAL NOT NULL DEFAULT 0.2,
                    system_prompt TEXT NOT NULL DEFAULT '',
                    updated_by INTEGER NOT NULL,
                    updated_at TEXT NOT NULL
                );
                "#,
            )
            .map_err(|e| format!("init schema failed: {e}"))?;
        let tx = guard.transaction().map_err(|e| e.to_string())?;
        Self::remove_legacy_reset_mail(&tx)?;
        tx.commit().map_err(|e| e.to_string())
    }

    // Upgrade old databases and backups before making them available. Only
    // invalidate outstanding links when a legacy mail record was actually
    // scrubbed, so a normal restart preserves newly issued links.
    fn remove_legacy_reset_mail(conn: &Connection) -> Result<(), String> {
        let scrubbed = conn.execute(
            "UPDATE smtp_outbox SET body = '', error = NULL
             WHERE (body <> '' OR error IS NOT NULL) AND
                   (subject = 'Reset your OpenLark password' OR instr(body, 'ol_rst_') > 0
                    OR instr(error, 'ol_rst_') > 0)",
            [],
        ).map_err(|e| format!("redact legacy reset mail: {e}"))?;
        if scrubbed > 0 {
            conn.execute("UPDATE password_reset_tokens SET used = 1 WHERE used = 0", [])
                .map_err(|e| format!("retire legacy reset links: {e}"))?;
        }
        Ok(())
    }

    pub fn with_conn<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        f(&guard)
    }

    pub fn get_iam_config(&self, kind: &str) -> Result<Option<String>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT config_json FROM iam_configs WHERE kind = ?1",
                params![kind],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn set_iam_config(&self, kind: &str, config_json: &str) -> Result<(), String> {
        let now = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO iam_configs (kind, config_json, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(kind) DO UPDATE SET config_json = excluded.config_json, updated_at = excluded.updated_at",
                params![kind, config_json, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_meta(&self, key: &str) -> Result<Option<String>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT value FROM kv_meta WHERE key = ?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO kv_meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn seed_if_empty(&self, legacy: Option<WorkspaceSnapshot>) -> Result<(), String> {
        if self.get_meta("seeded")?.as_deref() == Some("1") {
            self.reconcile_next_id()?;
            return Ok(());
        }

        let snap = legacy.unwrap_or_else(default_snapshot);
        let default_pw_hash = hash_password("openlark123", DEFAULT_PBKDF2_ITERATIONS)?;
        self.persist_full_snapshot_internal(&snap, Some(&default_pw_hash))?;
        self.set_meta("seeded", "1")?;
        self.reconcile_next_id()?;
        Ok(())
    }

    pub fn reconcile_next_id(&self) -> Result<u64, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut max_id = 10_000u64;
        for sql in [
            "SELECT COALESCE(MAX(id), 0) FROM users",
            "SELECT COALESCE(MAX(id), 0) FROM workspaces",
            "SELECT COALESCE(MAX(id), 0) FROM doc_meta",
            "SELECT COALESCE(MAX(id), 0) FROM comments",
            "SELECT COALESCE(MAX(id), 0) FROM attachments",
            "SELECT COALESCE(MAX(id), 0) FROM channels",
            "SELECT COALESCE(MAX(id), 0) FROM messages",
            "SELECT COALESCE(MAX(id), 0) FROM notifications",
            "SELECT COALESCE(MAX(id), 0) FROM ai_turns",
            "SELECT COALESCE(MAX(id), 0) FROM wiki_spaces",
            "SELECT COALESCE(MAX(id), 0) FROM surveys",
            "SELECT COALESCE(MAX(id), 0) FROM survey_responses",
            "SELECT COALESCE(MAX(id), 0) FROM audit_logs",
            "SELECT COALESCE(MAX(id), 0) FROM webhooks",
            "SELECT COALESCE(MAX(id), 0) FROM webhook_deliveries",
            "SELECT COALESCE(MAX(id), 0) FROM notification_channels",
            "SELECT COALESCE(MAX(id), 0) FROM personal_access_tokens",
            "SELECT COALESCE(MAX(id), 0) FROM org_departments",
            "SELECT COALESCE(MAX(id), 0) FROM org_groups",
            "SELECT COALESCE(MAX(id), 0) FROM org_invitations",
            "SELECT COALESCE(MAX(id), 0) FROM doc_shares",
            "SELECT COALESCE(MAX(id), 0) FROM doc_suggestions",
            "SELECT COALESCE(MAX(id), 0) FROM doc_version_entries",
            "SELECT COALESCE(MAX(id), 0) FROM designs",
            "SELECT COALESCE(MAX(id), 0) FROM design_versions",
        ] {
            if let Ok(v) = guard.query_row(sql, [], |r| r.get::<_, i64>(0)) {
                if v > 0 {
                    max_id = max_id.max(v as u64);
                }
            }
        }
        // Scan nested IDs inside bases and slides
        if let Ok(mut stmt) = guard.prepare("SELECT data_json FROM bases") {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                for row in rows.flatten() {
                    if let Ok(b) = serde_json::from_str::<BaseTable>(&row) {
                        for rec in b.records {
                            max_id = max_id.max(rec.id);
                        }
                    }
                }
            }
        }
        if let Ok(mut stmt) = guard.prepare("SELECT data_json FROM slides") {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                for row in rows.flatten() {
                    if let Ok(d) = serde_json::from_str::<SlideDeck>(&row) {
                        for p in d.pages {
                            max_id = max_id.max(p.id);
                            for el in p.elements {
                                max_id = max_id.max(el.id);
                            }
                        }
                    }
                }
            }
        }
        let stored = guard
            .query_row("SELECT value FROM kv_meta WHERE key = 'next_id'", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()
            .map_err(|e| e.to_string())?
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(10_000);
        let final_next = stored.max(max_id);
        guard
            .execute(
                "INSERT INTO kv_meta (key, value) VALUES ('next_id', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![final_next.to_string()],
            )
            .map_err(|e| e.to_string())?;
        Ok(final_next)
    }

    pub fn alloc_id(&self) -> Result<u64, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let current = guard
            .query_row("SELECT value FROM kv_meta WHERE key = 'next_id'", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()
            .map_err(|e| e.to_string())?
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(10_000);
        let next = current + 1;
        guard
            .execute(
                "INSERT INTO kv_meta (key, value) VALUES ('next_id', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![next.to_string()],
            )
            .map_err(|e| e.to_string())?;
        Ok(next)
    }

    pub fn set_next_id_min(&self, min_val: u64) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let current = guard
            .query_row("SELECT value FROM kv_meta WHERE key = 'next_id'", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()
            .map_err(|e| e.to_string())?
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(10_000);
        if min_val > current {
            guard
                .execute(
                    "INSERT INTO kv_meta (key, value) VALUES ('next_id', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![min_val.to_string()],
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn persist_full_snapshot_internal(
        &self,
        snap: &WorkspaceSnapshot,
        default_pw_hash: Option<&str>,
    ) -> Result<(), String> {
        let mut guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let tx = guard.transaction().map_err(|e| e.to_string())?;

        // Hashing takes far longer than everything else here, and nearly every call
        // finds all users present, so only hash when there is somebody to add.
        let user_exists = |id: u64, email: &str| -> Result<bool, String> {
            tx.query_row(
                "SELECT 1 FROM users WHERE email = ?1 OR id = ?2",
                params![email, id as i64],
                |_| Ok(()),
            )
            .optional()
            .map(|row| row.is_some())
            .map_err(|e| e.to_string())
        };
        let mut all_users_exist = user_exists(snap.user.id, &snap.user.email)?;
        for m in &snap.org_members {
            all_users_exist = all_users_exist && user_exists(m.id, &m.email)?;
        }
        let pw = match default_pw_hash {
            Some(hash) => hash.to_string(),
            None if all_users_exist => String::new(),
            None => hash_password("openlark123", DEFAULT_PBKDF2_ITERATIONS).unwrap_or_default(),
        };

        // Primary user
        tx.execute(
            "INSERT OR IGNORE INTO users (id, email, name, title, department, initials, password_hash, role, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'owner', ?8)",
            params![
                snap.user.id as i64,
                snap.user.email,
                snap.user.name,
                snap.user.title,
                snap.user.department,
                snap.user.initials,
                pw,
                snap.user.created_at
            ],
        )
        .map_err(|e| e.to_string())?;

        // Workspace roles stay in members_json. A directory entry must never
        // grant an instance-wide role, even when imported from a snapshot.
        for m in &snap.org_members {
            let initials: String = m.name.chars().take(1).collect();
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT id FROM users WHERE email = ?1 OR id = ?2",
                    params![m.email, m.id as i64],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if exists.is_none() {
                tx.execute(
                    "INSERT OR IGNORE INTO users (id, email, name, title, department, initials, password_hash, role, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'member', ?8)",
                    params![
                        m.id as i64,
                        m.email,
                        m.name,
                        m.title,
                        m.department,
                        initials,
                        pw,
                        snap.user.created_at
                    ],
                )
                .map_err(|e| e.to_string())?;
            }
        }

        let members_json = serde_json::to_string(&snap.org_members).unwrap_or_else(|_| "[]".into());
        for w in &snap.workspaces {
            tx.execute(
                "INSERT INTO workspaces (id, name, owner_id, members_json) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, owner_id=excluded.owner_id, members_json=excluded.members_json",
                params![w.id as i64, w.name, w.owner_id as i64, members_json],
            )
            .map_err(|e| e.to_string())?;
        }

        for sp in &snap.wiki_spaces {
            tx.execute(
                "INSERT INTO wiki_spaces (id, workspace_id, name, description, doc_count, member_count, updated_at, nodes_json)
                 VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, '[]')
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, description=excluded.description, doc_count=excluded.doc_count, member_count=excluded.member_count, updated_at=excluded.updated_at",
                params![sp.id as i64, sp.name, sp.description, sp.doc_count as i64, sp.member_count as i64, sp.updated_at],
            )
            .map_err(|e| e.to_string())?;
        }

        // Sync doc_meta (remove deleted, upsert current)
        let doc_ids: HashSet<u64> = snap.docs.iter().map(|d| d.id).collect();
        {
            let mut stmt = tx.prepare("SELECT id FROM doc_meta").map_err(|e| e.to_string())?;
            let existing: Vec<i64> = stmt
                .query_map([], |r| r.get(0))
                .map_err(|e| e.to_string())?
                .flatten()
                .collect();
            for eid in existing {
                if !doc_ids.contains(&(eid as u64)) {
                    tx.execute("DELETE FROM doc_meta WHERE id = ?1", params![eid])
                        .map_err(|e| e.to_string())?;
                }
            }
        }

        for d in &snap.docs {
            tx.execute(
                "INSERT INTO doc_meta (id, workspace_id, parent_id, title, icon, kind, creator_name, location, starred, pinned, trashed, deleted_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
                 ON CONFLICT(id) DO UPDATE SET workspace_id=excluded.workspace_id, parent_id=excluded.parent_id, title=excluded.title, icon=excluded.icon, kind=excluded.kind, creator_name=excluded.creator_name, location=excluded.location, starred=excluded.starred, pinned=excluded.pinned, trashed=excluded.trashed, deleted_at=excluded.deleted_at, updated_at=excluded.updated_at",
                params![
                    d.id as i64,
                    d.workspace_id as i64,
                    d.parent_id.map(|v| v as i64),
                    d.title,
                    d.icon,
                    d.kind,
                    d.creator_name,
                    d.location,
                    d.starred as i64,
                    d.pinned as i64,
                    d.trashed as i64,
                    d.deleted_at,
                    d.created_at,
                    d.updated_at
                ],
            )
            .map_err(|e| e.to_string())?;
        }

        for c in &snap.doc_contents {
            tx.execute(
                "INSERT INTO doc_contents (doc_id, markdown, callout, revision) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(doc_id) DO UPDATE SET markdown=excluded.markdown, callout=excluded.callout, revision=excluded.revision",
                params![c.doc_id as i64, c.markdown, c.callout, c.revision as i64],
            )
            .map_err(|e| e.to_string())?;
            for cm in &c.comments {
                tx.execute(
                    "INSERT OR IGNORE INTO comments (id, target_type, target_id, sub_id, author_name, body, resolved, reactions_json, created_at)
                     VALUES (?1, 'doc', ?2, 0, ?3, ?4, 0, '[]', ?5)",
                    params![cm.id as i64, c.doc_id as i64, cm.author_name, cm.body, cm.created_at],
                )
                .map_err(|e| e.to_string())?;
            }
        }

        for s in &snap.sheets {
            let json = serde_json::to_string(s).map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO sheets (doc_id, title, revision, data_json) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(doc_id) DO UPDATE SET title=excluded.title, revision=excluded.revision, data_json=excluded.data_json",
                params![s.doc_id as i64, s.title, s.revision as i64, json],
            )
            .map_err(|e| e.to_string())?;
        }

        for b in &snap.bases {
            let json = serde_json::to_string(b).map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO bases (doc_id, name, revision, data_json) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(doc_id) DO UPDATE SET name=excluded.name, revision=excluded.revision, data_json=excluded.data_json",
                params![b.doc_id as i64, b.name, b.revision as i64, json],
            )
            .map_err(|e| e.to_string())?;
        }

        for sl in &snap.slides {
            let json = serde_json::to_string(sl).map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO slides (doc_id, title, revision, data_json) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(doc_id) DO UPDATE SET title=excluded.title, revision=excluded.revision, data_json=excluded.data_json",
                params![sl.doc_id as i64, sl.title, sl.revision as i64, json],
            )
            .map_err(|e| e.to_string())?;
        }

        for bd in &snap.boards {
            let json = serde_json::to_string(bd).map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO boards (doc_id, title, revision, data_json) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(doc_id) DO UPDATE SET title=excluded.title, revision=excluded.revision, data_json=excluded.data_json",
                params![bd.doc_id as i64, bd.title, bd.revision as i64, json],
            )
            .map_err(|e| e.to_string())?;
        }

        for ch in &snap.channels {
            let kind_str = match ch.kind {
                ChannelKind::Group => "group",
                ChannelKind::Direct => "direct",
                ChannelKind::Bot => "bot",
            };
            tx.execute(
                "INSERT INTO channels (id, name, topic, kind, unread, member_count, last_message_preview, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, topic=excluded.topic, unread=excluded.unread, member_count=excluded.member_count, last_message_preview=excluded.last_message_preview, updated_at=excluded.updated_at",
                params![ch.id as i64, ch.name, ch.topic, kind_str, ch.unread as i64, ch.member_count as i64, ch.last_message_preview, ch.updated_at],
            )
            .map_err(|e| e.to_string())?;
        }

        for m in &snap.messages {
            tx.execute(
                "INSERT OR IGNORE INTO messages (id, channel_id, sender_id, sender_name, sender_initials, content, created_at, linked_doc_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    m.id as i64,
                    m.channel_id as i64,
                    m.sender_id as i64,
                    m.sender_name,
                    m.sender_initials,
                    m.content,
                    m.created_at,
                    m.linked_doc_id.map(|v| v as i64)
                ],
            )
            .map_err(|e| e.to_string())?;
        }

        for n in &snap.notifications {
            tx.execute(
                "INSERT INTO notifications (id, user_id, title, body, read, created_at) VALUES (?1, 1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET read=excluded.read",
                params![n.id as i64, n.title, n.body, n.read as i64, n.created_at],
            )
            .map_err(|e| e.to_string())?;
        }

        for turn in &snap.ai_turns {
            let cjson = serde_json::to_string(&turn.citations).unwrap_or_else(|_| "[]".into());
            tx.execute(
                "INSERT OR IGNORE INTO ai_turns (id, user_id, role, content, citations_json, created_at) VALUES (?1, 1, ?2, ?3, ?4, ?5)",
                params![turn.id as i64, turn.role, turn.content, cjson, turn.created_at],
            )
            .map_err(|e| e.to_string())?;
        }

        tx.execute(
            "INSERT INTO project_state (id, state_json) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET state_json=excluded.state_json",
            params![serde_json::to_string(&snap.projects).map_err(|e| e.to_string())?],
        ).map_err(|e| e.to_string())?;
        let noema_json = serde_json::to_string(&snap.noema).map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO noema_state (id, state_json) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET state_json=excluded.state_json",
            params![noema_json],
        )
        .map_err(|e| e.to_string())?;

        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Reconstructs a `WorkspaceSnapshot` from SQLite tables.
    pub fn load_snapshot(&self) -> Result<WorkspaceSnapshot, String> {
        let defaults = default_snapshot();
        let imported = self.get_meta("import_collaborators")?;
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;

        let user = guard
            .query_row(
                "SELECT id, email, name, title, department, initials, created_at FROM users ORDER BY id ASC LIMIT 1",
                [],
                |r| {
                    Ok(User {
                        id: r.get::<_, i64>(0)? as u64,
                        email: r.get(1)?,
                        name: r.get(2)?,
                        title: r.get(3)?,
                        department: r.get(4)?,
                        initials: r.get(5)?,
                        created_at: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or(defaults.user);

        let mut workspaces = Vec::new();
        let mut org_members = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT id, name, owner_id, members_json FROM workspaces ORDER BY id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        Workspace {
                            id: r.get::<_, i64>(0)? as u64,
                            name: r.get(1)?,
                            owner_id: r.get::<_, i64>(2)? as u64,
                        },
                        r.get::<_, String>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for (idx, row) in rows.enumerate() {
                if let Ok((w, mjson)) = row {
                    if idx == 0 {
                        if let Ok(parsed) = serde_json::from_str::<Vec<OrgMember>>(&mjson) {
                            org_members = parsed;
                        }
                    }
                    workspaces.push(w);
                }
            }
        }
        if org_members.is_empty() && imported.is_none() {
            org_members = defaults.org_members;
        }

        let mut wiki_spaces = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT id, name, description, doc_count, member_count, updated_at FROM wiki_spaces ORDER BY id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(WikiSpace {
                        id: r.get::<_, i64>(0)? as u64,
                        name: r.get(1)?,
                        description: r.get(2)?,
                        doc_count: r.get::<_, i64>(3)? as u32,
                        member_count: r.get::<_, i64>(4)? as u32,
                        updated_at: r.get(5)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                wiki_spaces.push(r);
            }
        }

        let mut docs = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT id, workspace_id, parent_id, title, icon, kind, creator_name, location, starred, pinned, trashed, deleted_at, created_at, updated_at FROM doc_meta ORDER BY id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(DocMeta {
                        id: r.get::<_, i64>(0)? as u64,
                        workspace_id: r.get::<_, i64>(1)? as u64,
                        parent_id: r.get::<_, Option<i64>>(2)?.map(|v| v as u64),
                        title: r.get(3)?,
                        icon: r.get(4)?,
                        kind: r.get(5)?,
                        creator_name: r.get(6)?,
                        location: r.get(7)?,
                        starred: r.get::<_, i64>(8)? != 0,
                        pinned: r.get::<_, i64>(9)? != 0,
                        trashed: r.get::<_, i64>(10)? != 0,
                        deleted_at: r.get(11)?,
                        created_at: r.get(12)?,
                        updated_at: r.get(13)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                docs.push(r);
            }
        }

        let mut comments_by_doc: BTreeMap<u64, Vec<DocComment>> = BTreeMap::new();
        {
            let mut stmt = guard
                .prepare("SELECT id, target_id, author_name, body, created_at FROM comments WHERE target_type = 'doc' ORDER BY id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(1)? as u64,
                        DocComment {
                            id: r.get::<_, i64>(0)? as u64,
                            author_name: r.get(2)?,
                            body: r.get(3)?,
                            created_at: r.get(4)?,
                        },
                    ))
                })
                .map_err(|e| e.to_string())?;
            for (did, cm) in rows.flatten() {
                comments_by_doc.entry(did).or_default().push(cm);
            }
        }

        let mut doc_contents = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT doc_id, markdown, callout, revision FROM doc_contents ORDER BY doc_id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    let did = r.get::<_, i64>(0)? as u64;
                    Ok(DocContent {
                        doc_id: did,
                        markdown: r.get(1)?,
                        callout: r.get(2)?,
                        revision: r.get::<_, i64>(3)? as u64,
                        comments: Vec::new(),
                    })
                })
                .map_err(|e| e.to_string())?;
            for mut dc in rows.flatten() {
                if let Some(cms) = comments_by_doc.remove(&dc.doc_id) {
                    dc.comments = cms;
                }
                doc_contents.push(dc);
            }
        }

        let mut sheets = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT data_json FROM sheets ORDER BY doc_id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            for j in rows.flatten() {
                if let Ok(s) = serde_json::from_str::<SheetWorkbook>(&j) {
                    sheets.push(s);
                }
            }
        }

        let mut bases = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT data_json FROM bases ORDER BY doc_id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            for j in rows.flatten() {
                if let Ok(b) = serde_json::from_str::<BaseTable>(&j) {
                    bases.push(b);
                }
            }
        }

        let mut slides = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT data_json FROM slides ORDER BY doc_id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            for j in rows.flatten() {
                if let Ok(s) = serde_json::from_str::<SlideDeck>(&j) {
                    slides.push(s);
                }
            }
        }

        let mut boards = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT data_json FROM boards ORDER BY doc_id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            for j in rows.flatten() {
                if let Ok(b) = serde_json::from_str::<WhiteboardDoc>(&j) {
                    boards.push(b);
                }
            }
        }

        let mut channels = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT id, name, topic, kind, unread, member_count, last_message_preview, updated_at FROM channels ORDER BY id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    let k = r.get::<_, String>(3)?;
                    let kind = match k.as_str() {
                        "direct" => ChannelKind::Direct,
                        "bot" => ChannelKind::Bot,
                        _ => ChannelKind::Group,
                    };
                    Ok(Channel {
                        id: r.get::<_, i64>(0)? as u64,
                        name: r.get(1)?,
                        topic: r.get(2)?,
                        kind,
                        unread: r.get::<_, i64>(4)? as u32,
                        member_count: r.get::<_, i64>(5)? as u32,
                        last_message_preview: r.get(6)?,
                        updated_at: r.get(7)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for c in rows.flatten() {
                channels.push(c);
            }
        }

        let mut messages = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT id, channel_id, sender_id, sender_name, sender_initials, content, created_at, linked_doc_id FROM messages ORDER BY id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(ChatMessage {
                        id: r.get::<_, i64>(0)? as u64,
                        channel_id: r.get::<_, i64>(1)? as u64,
                        sender_id: r.get::<_, i64>(2)? as u64,
                        sender_name: r.get(3)?,
                        sender_initials: r.get(4)?,
                        content: r.get(5)?,
                        created_at: r.get(6)?,
                        linked_doc_id: r.get::<_, Option<i64>>(7)?.map(|v| v as u64),
                    })
                })
                .map_err(|e| e.to_string())?;
            for m in rows.flatten() {
                messages.push(m);
            }
        }

        let mut notifications = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT id, title, body, read, created_at FROM notifications ORDER BY id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(NotificationItem {
                        id: r.get::<_, i64>(0)? as u64,
                        title: r.get(1)?,
                        body: r.get(2)?,
                        read: r.get::<_, i64>(3)? != 0,
                        created_at: r.get(4)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for n in rows.flatten() {
                notifications.push(n);
            }
        }

        let mut ai_turns = Vec::new();
        {
            let mut stmt = guard
                .prepare("SELECT id, role, content, citations_json, created_at FROM ai_turns ORDER BY id ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    let cjson = r.get::<_, String>(3)?;
                    let citations = serde_json::from_str(&cjson).unwrap_or_default();
                    Ok(AiTurn {
                        id: r.get::<_, i64>(0)? as u64,
                        role: r.get(1)?,
                        content: r.get(2)?,
                        citations,
                        created_at: r.get(4)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for t in rows.flatten() {
                ai_turns.push(t);
            }
        }

        let mut attachments = Vec::new();
        {
            let mut stmt = guard
                .prepare(
                    "SELECT a.id, a.doc_id, a.name, a.mime, a.size, a.created_at, i.extracted_text
                     FROM attachments a
                     LEFT JOIN attachment_text_index i ON i.attachment_id = a.id
                     ORDER BY a.id ASC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    let aid = r.get::<_, i64>(0)? as u64;
                    Ok(AttachmentMeta {
                        id: aid,
                        doc_id: r.get::<_, i64>(1)? as u64,
                        name: r.get(2)?,
                        mime: r.get(3)?,
                        size: r.get::<_, i64>(4)? as u64,
                        url: format!("/api/files/{aid}"),
                        extracted_text: r.get(6)?,
                        created_at: r.get(5)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for a in rows.flatten() {
                attachments.push(a);
            }
        }

        let noema = guard
            .query_row(
                "SELECT state_json FROM noema_state WHERE id = 1",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .and_then(|raw| serde_json::from_str::<openlark_core::noema::NoemaMemoryState>(&raw).ok())
            .unwrap_or(defaults.noema);

        let projects = guard.query_row(
            "SELECT state_json FROM project_state WHERE id = 1", [],
            |row| row.get::<_, String>(0),
        ).optional().map_err(|e| e.to_string())?
        .map(|text| serde_json::from_str(&text)).transpose()
        .map_err(|e| e.to_string())?.unwrap_or_default();

        Ok(WorkspaceSnapshot {
            projects,
            visits: Default::default(),
            user,
            workspaces,
            collaborators: match imported {
                Some(s) => serde_json::from_str(&s).map_err(|e| e.to_string())?,
                None => defaults.collaborators,
            },
            wiki_spaces,
            org_members,
            channels,
            messages,
            notifications,
            docs,
            doc_contents,
            sheets,
            bases,
            slides,
            boards,
            ai_turns,
            attachments,
            noema,
        })
    }

    // -----------------------------------------------------------------------
    // Users, Sessions, PATs, MFA
    // -----------------------------------------------------------------------

    pub fn create_user(
        &self,
        email: &str,
        name: &str,
        password_hash: &str,
    ) -> Result<(User, Workspace), String> {
        let email_norm = email.trim().to_ascii_lowercase();
        if self.user_by_email(&email_norm)?.is_some() {
            return Err("conflict: email already registered".into());
        }
        let uid = self.alloc_id()?;
        let ws_id = self.alloc_id()?;
        let initials: String = name.chars().take(1).collect();
        let created_at = chrono::Utc::now().format("%Y-%m-%d").to_string();

        let user = User {
            id: uid,
            email: email_norm.clone(),
            name: name.to_string(),
            title: "成员".to_string(),
            department: "团队成员".to_string(),
            initials,
            created_at: created_at.clone(),
        };
        let ws = Workspace {
            id: ws_id,
            name: format!("{name} 的空间"),
            owner_id: uid,
        };
        let member = OrgMember {
            id: uid,
            name: name.to_string(),
            email: email_norm.clone(),
            department: "团队成员".to_string(),
            title: "成员".to_string(),
            role: "owner".to_string(),
            mfa_enabled: false,
        };
        let members_json = serde_json::to_string(&vec![member]).unwrap_or_else(|_| "[]".into());

        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO users (id, email, name, title, department, initials, password_hash, role, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'member', ?8)",
                params![
                    uid as i64,
                    email_norm,
                    user.name,
                    user.title,
                    user.department,
                    user.initials,
                    password_hash,
                    created_at
                ],
            )
            .map_err(|e| format!("insert user: {e}"))?;
        guard
            .execute(
                "INSERT INTO workspaces (id, name, owner_id, members_json) VALUES (?1, ?2, ?3, ?4)",
                params![ws.id as i64, ws.name, ws.owner_id as i64, members_json],
            )
            .map_err(|e| format!("insert workspace: {e}"))?;
        Ok((user, ws))
    }

    pub fn user_by_email(&self, email: &str) -> Result<Option<UserRecord>, String> {
        let email_norm = email.trim().to_ascii_lowercase();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT id, email, name, title, department, initials, password_hash, role, created_at FROM users WHERE lower(email) = ?1",
                params![email_norm],
                |r| {
                    Ok(UserRecord {
                        user: User {
                            id: r.get::<_, i64>(0)? as u64,
                            email: r.get(1)?,
                            name: r.get(2)?,
                            title: r.get(3)?,
                            department: r.get(4)?,
                            initials: r.get(5)?,
                            created_at: r.get(8)?,
                        },
                        password_hash: r.get(6)?,
                        role: r.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn user_by_id(&self, uid: u64) -> Result<Option<UserRecord>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT id, email, name, title, department, initials, password_hash, role, created_at FROM users WHERE id = ?1",
                params![uid as i64],
                |r| {
                    Ok(UserRecord {
                        user: User {
                            id: r.get::<_, i64>(0)? as u64,
                            email: r.get(1)?,
                            name: r.get(2)?,
                            title: r.get(3)?,
                            department: r.get(4)?,
                            initials: r.get(5)?,
                            created_at: r.get(8)?,
                        },
                        password_hash: r.get(6)?,
                        role: r.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn update_user_password(&self, uid: u64, new_hash: &str) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "UPDATE users SET password_hash = ?1 WHERE id = ?2",
                params![new_hash, uid as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn user_workspaces(&self, uid: u64) -> Result<Vec<Workspace>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT id, name, owner_id, members_json FROM workspaces ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    Workspace {
                        id: r.get::<_, i64>(0)? as u64,
                        name: r.get(1)?,
                        owner_id: r.get::<_, i64>(2)? as u64,
                    },
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for (ws, mjson) in rows.flatten() {
            if ws.owner_id == uid {
                out.push(ws);
                continue;
            }
            if let Ok(members) = serde_json::from_str::<Vec<OrgMember>>(&mjson) {
                if members.iter().any(|m| m.id == uid) {
                    out.push(ws);
                }
            }
        }
        Ok(out)
    }

    pub fn create_session(
        &self,
        token_hash: &str,
        user_id: u64,
        device: &str,
        ip: &str,
        user_agent: &str,
        ttl_secs: i64,
    ) -> Result<(), String> {
        let now = chrono::Utc::now();
        let now_str = now.to_rfc3339();
        let expires_at = now.timestamp() + ttl_secs;
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO sessions (token_hash, user_id, device, ip, user_agent, created_at, last_seen_at, expires_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7)",
                params![token_hash, user_id as i64, device, ip, user_agent, now_str, expires_at],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn session_user_id(&self, token_hash: &str) -> Result<Option<u64>, String> {
        let now_ts = chrono::Utc::now().timestamp();
        let now_str = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let uid: Option<i64> = guard
            .query_row(
                "SELECT user_id FROM sessions WHERE token_hash = ?1 AND expires_at > ?2",
                params![token_hash, now_ts],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if uid.is_some() {
            let _ = guard.execute(
                "UPDATE sessions SET last_seen_at = ?1 WHERE token_hash = ?2",
                params![now_str, token_hash],
            );
        }
        Ok(uid.map(|v| v as u64))
    }

    pub fn delete_session(&self, token_hash: &str) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute("DELETE FROM sessions WHERE token_hash = ?1", params![token_hash])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_user_sessions(&self, user_id: u64, current_hash: Option<&str>) -> Result<Vec<SessionInfo>, String> {
        let now_ts = chrono::Utc::now().timestamp();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT token_hash, device, ip, user_agent, created_at, last_seen_at FROM sessions WHERE user_id = ?1 AND expires_at > ?2 ORDER BY created_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![user_id as i64, now_ts], |r| {
                let hash: String = r.get(0)?;
                Ok(SessionInfo {
                    id: hash.chars().take(16).collect(),
                    device: r.get(1)?,
                    ip: r.get(2)?,
                    user_agent: r.get(3)?,
                    current: current_hash == Some(hash.as_str()),
                    created_at: r.get(4)?,
                    last_seen_at: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn revoke_user_session(&self, user_id: u64, sid_prefix: &str) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute(
                "DELETE FROM sessions WHERE user_id = ?1 AND (token_hash = ?2 OR substr(token_hash, 1, 16) = ?2)",
                params![user_id as i64, sid_prefix],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn revoke_other_sessions(&self, user_id: u64, current_hash: &str) -> Result<usize, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute(
                "DELETE FROM sessions WHERE user_id = ?1 AND token_hash <> ?2",
                params![user_id as i64, current_hash],
            )
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_pat(
        &self,
        user_id: u64,
        name: &str,
        prefix: &str,
        token_hash: &str,
        scopes: &[String],
        expires_at: Option<String>,
        raw_token: String,
    ) -> Result<PatTokenInfo, String> {
        let id = self.alloc_id()?;
        let created_at = chrono::Utc::now().to_rfc3339();
        let scopes_json = serde_json::to_string(scopes).unwrap_or_else(|_| "[]".into());
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO personal_access_tokens (id, user_id, name, prefix, token_hash, scopes_json, expires_at, last_used_at, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8)",
                params![id as i64, user_id as i64, name, prefix, token_hash, scopes_json, expires_at, created_at],
            )
            .map_err(|e| e.to_string())?;
        Ok(PatTokenInfo {
            id,
            name: name.to_string(),
            prefix: prefix.to_string(),
            scopes: scopes.to_vec(),
            expires_at,
            last_used_at: None,
            created_at,
            token: Some(raw_token),
        })
    }

    pub fn list_pats(&self, user_id: u64) -> Result<Vec<PatTokenInfo>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT id, name, prefix, scopes_json, expires_at, last_used_at, created_at FROM personal_access_tokens WHERE user_id = ?1 ORDER BY id DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![user_id as i64], |r| {
                let sjson: String = r.get(3)?;
                let scopes = serde_json::from_str(&sjson).unwrap_or_default();
                Ok(PatTokenInfo {
                    id: r.get::<_, i64>(0)? as u64,
                    name: r.get(1)?,
                    prefix: r.get(2)?,
                    scopes,
                    expires_at: r.get(4)?,
                    last_used_at: r.get(5)?,
                    created_at: r.get(6)?,
                    token: None,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn verify_pat(&self, token_hash: &str) -> Result<Option<(u64, Vec<String>)>, String> {
        let now_str = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let row: Option<(i64, String, Option<String>)> = guard
            .query_row(
                "SELECT user_id, scopes_json, expires_at FROM personal_access_tokens WHERE token_hash = ?1",
                params![token_hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((uid, sjson, exp)) = row else {
            return Ok(None);
        };
        if let Some(exp_str) = exp {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&exp_str) {
                if dt.timestamp() < chrono::Utc::now().timestamp() {
                    return Ok(None);
                }
            }
        }
        let _ = guard.execute(
            "UPDATE personal_access_tokens SET last_used_at = ?1 WHERE token_hash = ?2",
            params![now_str, token_hash],
        );
        let scopes = serde_json::from_str(&sjson).unwrap_or_default();
        Ok(Some((uid as u64, scopes)))
    }

    pub fn delete_pat(&self, user_id: u64, tid: u64) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute(
                "DELETE FROM personal_access_tokens WHERE id = ?1 AND user_id = ?2",
                params![tid as i64, user_id as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn get_mfa(&self, user_id: u64) -> Result<Option<(bool, String, Vec<String>)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let row: Option<(i64, String, String)> = guard
            .query_row(
                "SELECT enabled, secret_enc, recovery_codes_json FROM user_mfa WHERE user_id = ?1",
                params![user_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(row.map(|(en, sec, rc)| {
            (
                en != 0,
                sec,
                serde_json::from_str(&rc).unwrap_or_default(),
            )
        }))
    }

    pub fn save_mfa(
        &self,
        user_id: u64,
        enabled: bool,
        secret_enc: &str,
        recovery_hashes: &[String],
    ) -> Result<(), String> {
        let now = chrono::Utc::now().to_rfc3339();
        let rc_json = serde_json::to_string(recovery_hashes).unwrap_or_else(|_| "[]".into());
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO user_mfa (user_id, enabled, secret_enc, recovery_codes_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(user_id) DO UPDATE SET enabled=excluded.enabled, secret_enc=excluded.secret_enc, recovery_codes_json=excluded.recovery_codes_json, updated_at=excluded.updated_at",
                params![user_id as i64, enabled as i64, secret_enc, rc_json, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_mfa(&self, user_id: u64) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute("DELETE FROM user_mfa WHERE user_id = ?1", params![user_id as i64])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn create_mfa_challenge(&self, token_hash: &str, user_id: u64, ttl_secs: i64) -> Result<(), String> {
        let exp = chrono::Utc::now().timestamp() + ttl_secs;
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO mfa_challenges (token_hash, user_id, expires_at) VALUES (?1, ?2, ?3)",
                params![token_hash, user_id as i64, exp],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn consume_mfa_challenge(&self, token_hash: &str) -> Result<Option<u64>, String> {
        let now_ts = chrono::Utc::now().timestamp();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let uid: Option<i64> = guard
            .query_row(
                "SELECT user_id FROM mfa_challenges WHERE token_hash = ?1 AND expires_at > ?2",
                params![token_hash, now_ts],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if uid.is_some() {
            let _ = guard.execute("DELETE FROM mfa_challenges WHERE token_hash = ?1", params![token_hash]);
        }
        Ok(uid.map(|v| v as u64))
    }

    // -----------------------------------------------------------------------
    // CRDT Doc Ops, Snapshots, Heads, Version Entries
    // -----------------------------------------------------------------------

    pub fn get_doc_head(&self, doc_id: u64) -> Result<(u64, u64), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let row: Option<(i64, i64)> = guard
            .query_row(
                "SELECT head_seq, history_epoch FROM doc_heads WHERE doc_id = ?1",
                params![doc_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(row.map(|(h, e)| (h as u64, e.max(1) as u64)).unwrap_or((0, 1)))
    }

    pub fn set_doc_head(&self, doc_id: u64, head_seq: u64, history_epoch: u64) -> Result<(), String> {
        let now = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO doc_heads (doc_id, head_seq, history_epoch, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(doc_id) DO UPDATE SET head_seq=excluded.head_seq, history_epoch=excluded.history_epoch, updated_at=excluded.updated_at",
                params![doc_id as i64, head_seq as i64, history_epoch.max(1) as i64, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn append_doc_ops(
        &self,
        doc_id: u64,
        author_id: u64,
        first_seq: u64,
        encoded_ops: &[Vec<u8>],
        history_epoch: u64,
    ) -> Result<u64, String> {
        let now = chrono::Utc::now().to_rfc3339();
        let mut guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let tx = guard.transaction().map_err(|e| e.to_string())?;
        for (seq, op_bytes) in (first_seq..).zip(encoded_ops.iter()) {
            tx.execute(
                "INSERT OR REPLACE INTO doc_ops (doc_id, seq, author_id, op_bytes, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![doc_id as i64, seq as i64, author_id as i64, op_bytes, now],
            )
            .map_err(|e| e.to_string())?;
        }
        let new_head = first_seq + encoded_ops.len() as u64 - 1;
        tx.execute(
            "INSERT INTO doc_heads (doc_id, head_seq, history_epoch, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(doc_id) DO UPDATE SET head_seq=excluded.head_seq, history_epoch=excluded.history_epoch, updated_at=excluded.updated_at",
            params![doc_id as i64, new_head as i64, history_epoch.max(1) as i64, now],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(new_head)
    }

    pub fn load_doc_ops_after(&self, doc_id: u64, after_seq: u64) -> Result<Vec<StoredDocOp>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT doc_id, seq, author_id, op_bytes FROM doc_ops WHERE doc_id = ?1 AND seq > ?2 ORDER BY seq ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![doc_id as i64, after_seq as i64], |r| {
                Ok(StoredDocOp {
                    doc_id: r.get::<_, i64>(0)? as u64,
                    seq: r.get::<_, i64>(1)? as u64,
                    author_id: r.get::<_, i64>(2)? as u64,
                    op_bytes: r.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn save_doc_snapshot(&self, doc_id: u64, seq: u64, state_bytes: &[u8]) -> Result<(), String> {
        let now = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT OR REPLACE INTO doc_snapshots (doc_id, seq, state_bytes, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![doc_id as i64, seq as i64, state_bytes, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Writes the Markdown of one document without touching the rest of the workspace.
    pub fn save_doc_content(&self, content: &DocContent) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO doc_contents (doc_id, markdown, callout, revision) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(doc_id) DO UPDATE SET markdown=excluded.markdown, callout=excluded.callout, revision=excluded.revision",
                params![
                    content.doc_id as i64,
                    content.markdown,
                    content.callout,
                    content.revision as i64
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// The first snapshot still stored for a document.
    pub fn load_oldest_doc_snapshot(&self, doc_id: u64) -> Result<Option<(u64, Vec<u8>)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT seq, state_bytes FROM doc_snapshots WHERE doc_id = ?1 ORDER BY seq ASC LIMIT 1",
                params![doc_id as i64],
                |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn load_latest_doc_snapshot(&self, doc_id: u64) -> Result<Option<(u64, Vec<u8>)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let row: Option<(i64, Vec<u8>)> = guard
            .query_row(
                "SELECT seq, state_bytes FROM doc_snapshots WHERE doc_id = ?1 ORDER BY seq DESC LIMIT 1",
                params![doc_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(row.map(|(s, b)| (s as u64, b)))
    }

    pub fn reset_doc_history_with_snapshot(
        &self,
        doc_id: u64,
        new_seq: u64,
        new_epoch: u64,
        state_bytes: &[u8],
    ) -> Result<(), String> {
        let now = chrono::Utc::now().to_rfc3339();
        let mut guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let tx = guard.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM doc_ops WHERE doc_id = ?1", params![doc_id as i64])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM doc_snapshots WHERE doc_id = ?1", params![doc_id as i64])
            .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO doc_snapshots (doc_id, seq, state_bytes, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![doc_id as i64, new_seq as i64, state_bytes, now],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO doc_heads (doc_id, head_seq, history_epoch, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(doc_id) DO UPDATE SET head_seq=excluded.head_seq, history_epoch=excluded.history_epoch, updated_at=excluded.updated_at",
            params![doc_id as i64, new_seq as i64, new_epoch.max(1) as i64, now],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_doc_version(
        &self,
        doc_id: u64,
        seq: u64,
        title: &str,
        label: &str,
        author_name: &str,
        kind: &str,
        markdown: &str,
        snapshot_bytes: Option<&[u8]>,
    ) -> Result<DocVersionSummary, String> {
        let id = self.alloc_id()?;
        let created_at = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO doc_version_entries (id, doc_id, seq, title, label, author_name, kind, markdown, snapshot_bytes, trashed, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10)",
                params![id as i64, doc_id as i64, seq as i64, title, label, author_name, kind, markdown, snapshot_bytes, created_at],
            )
            .map_err(|e| e.to_string())?;
        Ok(DocVersionSummary {
            seq,
            doc_id,
            title: title.to_string(),
            label: label.to_string(),
            author_name: author_name.to_string(),
            kind: kind.to_string(),
            created_at,
        })
    }

    pub fn list_doc_versions(&self, doc_id: u64, include_trashed: bool) -> Result<Vec<DocVersionSummary>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let sql = if include_trashed {
            "SELECT seq, doc_id, title, label, author_name, kind, created_at FROM doc_version_entries WHERE doc_id = ?1 AND trashed = 1 ORDER BY id DESC"
        } else {
            "SELECT seq, doc_id, title, label, author_name, kind, created_at FROM doc_version_entries WHERE doc_id = ?1 AND trashed = 0 ORDER BY id DESC"
        };
        let mut stmt = guard.prepare(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![doc_id as i64], |r| {
                Ok(DocVersionSummary {
                    seq: r.get::<_, i64>(0)? as u64,
                    doc_id: r.get::<_, i64>(1)? as u64,
                    title: r.get(2)?,
                    label: r.get(3)?,
                    author_name: r.get(4)?,
                    kind: r.get(5)?,
                    created_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    #[allow(clippy::type_complexity)]
    pub fn get_doc_version(&self, doc_id: u64, seq_or_id: u64) -> Result<Option<(DocVersionDetail, Option<Vec<u8>>)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        type DocVersionRow = (i64, i64, String, String, String, String, Option<Vec<u8>>);
        let row: Option<DocVersionRow> = guard
            .query_row(
                "SELECT seq, doc_id, title, markdown, author_name, created_at, snapshot_bytes
                 FROM doc_version_entries
                 WHERE doc_id = ?1 AND (seq = ?2 OR id = ?2)
                 ORDER BY id DESC LIMIT 1",
                params![doc_id as i64, seq_or_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(row.map(|(seq, did, title, markdown, author_name, created_at, snap)| {
            let b64 = snap.as_ref().map(|b| B64.encode(b));
            (
                DocVersionDetail {
                    seq: seq as u64,
                    doc_id: did as u64,
                    title,
                    markdown,
                    author_name,
                    created_at,
                    snapshot_base64: b64,
                },
                snap,
            )
        }))
    }

    pub fn update_version_entry_status(&self, doc_id: u64, entry: u64, label: Option<&str>, trashed: Option<bool>) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut updated = 0;
        if let Some(lbl) = label {
            updated += guard
                .execute(
                    "UPDATE doc_version_entries SET label = ?1 WHERE doc_id = ?2 AND (seq = ?3 OR id = ?3)",
                    params![lbl, doc_id as i64, entry as i64],
                )
                .map_err(|e| e.to_string())?;
        }
        if let Some(tr) = trashed {
            updated += guard
                .execute(
                    "UPDATE doc_version_entries SET trashed = ?1 WHERE doc_id = ?2 AND (seq = ?3 OR id = ?3)",
                    params![tr as i64, doc_id as i64, entry as i64],
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(updated > 0)
    }

    // -----------------------------------------------------------------------
    // Shares, Link Passwords, Suggestions, Synced Blocks, Reactions, Comments
    // -----------------------------------------------------------------------

    pub fn get_doc_shares(&self, doc_id: u64) -> Result<Vec<ShareEntry>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT subject_type, subject_id, subject_name, email, role FROM doc_shares WHERE doc_id = ?1 ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![doc_id as i64], |r| {
                Ok(ShareEntry {
                    subject_type: r.get(0)?,
                    subject_id: r.get::<_, i64>(1)? as u64,
                    subject_name: r.get(2)?,
                    email: r.get(3)?,
                    role: r.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn set_doc_shares(&self, doc_id: u64, shares: &[ShareEntry]) -> Result<(), String> {
        let mut guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let tx = guard.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM doc_shares WHERE doc_id = ?1", params![doc_id as i64])
            .map_err(|e| e.to_string())?;
        for (i, s) in shares.iter().enumerate() {
            let sid = (doc_id * 1000) + (i as u64) + 1;
            tx.execute(
                "INSERT INTO doc_shares (id, doc_id, subject_type, subject_id, subject_name, email, role) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![sid as i64, doc_id as i64, s.subject_type, s.subject_id as i64, s.subject_name, s.email, s.role],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_share_link(&self, doc_id: u64) -> Result<Option<(ShareLinkInfo, Option<String>)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let row: Option<(String, Option<String>)> = guard
            .query_row(
                "SELECT link_json, password_hash FROM doc_link_passwords WHERE doc_id = ?1",
                params![doc_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((ljson, pw)) = row else {
            return Ok(None);
        };
        let info: ShareLinkInfo = serde_json::from_str(&ljson).map_err(|e| e.to_string())?;
        Ok(Some((info, pw)))
    }

    pub fn set_share_link(&self, doc_id: u64, info: &ShareLinkInfo, pw_hash: Option<String>) -> Result<(), String> {
        let ljson = serde_json::to_string(info).map_err(|e| e.to_string())?;
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO doc_link_passwords (doc_id, link_json, password_hash) VALUES (?1, ?2, ?3)
                 ON CONFLICT(doc_id) DO UPDATE SET link_json=excluded.link_json, password_hash=COALESCE(excluded.password_hash, doc_link_passwords.password_hash)",
                params![doc_id as i64, ljson, pw_hash],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_share_link_password(&self, doc_id: u64, pw_hash: Option<String>) -> Result<Option<ShareLinkInfo>, String> {
        let existing = self.get_share_link(doc_id)?;
        let Some((mut info, _)) = existing else {
            return Ok(None);
        };
        info.has_password = pw_hash.is_some();
        let ljson = serde_json::to_string(&info).map_err(|e| e.to_string())?;
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "UPDATE doc_link_passwords SET link_json = ?1, password_hash = ?2 WHERE doc_id = ?3",
                params![ljson, pw_hash, doc_id as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(Some(info))
    }

    pub fn find_doc_by_share_token(&self, token: &str) -> Result<Option<(u64, ShareLinkInfo, Option<String>)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT doc_id, link_json, password_hash FROM doc_link_passwords")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)? as u64,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for (doc_id, ljson, pw) in rows.flatten() {
            if let Ok(info) = serde_json::from_str::<ShareLinkInfo>(&ljson) {
                if info.enabled && info.token == token {
                    return Ok(Some((doc_id, info, pw)));
                }
            }
        }
        Ok(None)
    }

    pub fn list_shared_doc_ids_for_user(&self, uid: u64, email: &str) -> Result<Vec<(u64, String)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT doc_id, role FROM doc_shares WHERE (subject_type = 'user' AND subject_id = ?1) OR lower(email) = lower(?2)")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![uid as i64, email], |r| {
                Ok((r.get::<_, i64>(0)? as u64, r.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn list_suggestions(&self, doc_id: u64) -> Result<Vec<DocSuggestion>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT id, doc_id, author_name, block_id, original_text, suggested_text, note, status, created_at, updated_at FROM doc_suggestions WHERE doc_id = ?1 ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![doc_id as i64], |r| {
                Ok(DocSuggestion {
                    id: r.get::<_, i64>(0)? as u64,
                    doc_id: r.get::<_, i64>(1)? as u64,
                    author_name: r.get(2)?,
                    block_id: r.get(3)?,
                    original_text: r.get(4)?,
                    suggested_text: r.get(5)?,
                    note: r.get(6)?,
                    status: r.get(7)?,
                    created_at: r.get(8)?,
                    updated_at: r.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn create_suggestion(&self, s: &DocSuggestion) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO doc_suggestions (id, doc_id, author_name, block_id, original_text, suggested_text, note, status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![s.id as i64, s.doc_id as i64, s.author_name, s.block_id, s.original_text, s.suggested_text, s.note, s.status, s.created_at, s.updated_at],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_suggestion(&self, doc_id: u64, sid: u64, note: Option<&str>, status: Option<&str>) -> Result<Option<DocSuggestion>, String> {
        let now = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        if let Some(n) = note {
            guard
                .execute(
                    "UPDATE doc_suggestions SET note = ?1, updated_at = ?2 WHERE doc_id = ?3 AND id = ?4",
                    params![n, now, doc_id as i64, sid as i64],
                )
                .map_err(|e| e.to_string())?;
        }
        if let Some(st) = status {
            guard
                .execute(
                    "UPDATE doc_suggestions SET status = ?1, updated_at = ?2 WHERE doc_id = ?3 AND id = ?4",
                    params![st, now, doc_id as i64, sid as i64],
                )
                .map_err(|e| e.to_string())?;
        }
        guard
            .query_row(
                "SELECT id, doc_id, author_name, block_id, original_text, suggested_text, note, status, created_at, updated_at FROM doc_suggestions WHERE doc_id = ?1 AND id = ?2",
                params![doc_id as i64, sid as i64],
                |r| {
                    Ok(DocSuggestion {
                        id: r.get::<_, i64>(0)? as u64,
                        doc_id: r.get::<_, i64>(1)? as u64,
                        author_name: r.get(2)?,
                        block_id: r.get(3)?,
                        original_text: r.get(4)?,
                        suggested_text: r.get(5)?,
                        note: r.get(6)?,
                        status: r.get(7)?,
                        created_at: r.get(8)?,
                        updated_at: r.get(9)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn save_synced_block(&self, blk: &SyncedBlock) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO synced_blocks (id, doc_id, title, markdown, revision, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO UPDATE SET title=excluded.title, markdown=excluded.markdown, revision=excluded.revision, updated_at=excluded.updated_at",
                params![blk.id, blk.doc_id as i64, blk.title, blk.markdown, blk.revision as i64, blk.updated_at],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_synced_block(&self, sid: &str) -> Result<Option<SyncedBlock>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT id, doc_id, title, markdown, revision, updated_at FROM synced_blocks WHERE id = ?1",
                params![sid],
                |r| {
                    Ok(SyncedBlock {
                        id: r.get(0)?,
                        doc_id: r.get::<_, i64>(1)? as u64,
                        title: r.get(2)?,
                        markdown: r.get(3)?,
                        revision: r.get::<_, i64>(4)? as u64,
                        updated_at: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn toggle_doc_reaction(&self, doc_id: u64, user_id: u64, emoji: &str) -> Result<Vec<(String, u64)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let exists: Option<i64> = guard
            .query_row(
                "SELECT 1 FROM doc_reactions WHERE doc_id = ?1 AND user_id = ?2 AND emoji = ?3",
                params![doc_id as i64, user_id as i64, emoji],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if exists.is_some() {
            guard
                .execute(
                    "DELETE FROM doc_reactions WHERE doc_id = ?1 AND user_id = ?2 AND emoji = ?3",
                    params![doc_id as i64, user_id as i64, emoji],
                )
                .map_err(|e| e.to_string())?;
        } else {
            guard
                .execute(
                    "INSERT INTO doc_reactions (doc_id, user_id, emoji) VALUES (?1, ?2, ?3)",
                    params![doc_id as i64, user_id as i64, emoji],
                )
                .map_err(|e| e.to_string())?;
        }
        drop(guard);
        self.list_doc_reactions(doc_id)
    }

    pub fn list_doc_reactions(&self, doc_id: u64) -> Result<Vec<(String, u64)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT emoji, COUNT(*) FROM doc_reactions WHERE doc_id = ?1 GROUP BY emoji ORDER BY emoji ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![doc_id as i64], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn list_comments(&self, target_type: &str, target_id: u64) -> Result<Vec<Value>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT id, sub_id, author_name, body, resolved, reactions_json, created_at FROM comments WHERE target_type = ?1 AND target_id = ?2 ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![target_type, target_id as i64], |r| {
                let reactions: Value = serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or(json!([]));
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "subId": r.get::<_, i64>(1)?,
                    "authorName": r.get::<_, String>(2)?,
                    "body": r.get::<_, String>(3)?,
                    "resolved": r.get::<_, i64>(4)? != 0,
                    "reactions": reactions,
                    "createdAt": r.get::<_, String>(6)?,
                }))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn add_comment(&self, target_type: &str, target_id: u64, sub_id: u64, author_name: &str, body: &str) -> Result<Value, String> {
        let id = self.alloc_id()?;
        let created_at = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO comments (id, target_type, target_id, sub_id, author_name, body, resolved, reactions_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, '[]', ?7)",
                params![id as i64, target_type, target_id as i64, sub_id as i64, author_name, body, created_at],
            )
            .map_err(|e| e.to_string())?;
        Ok(json!({
            "id": id,
            "subId": sub_id,
            "authorName": author_name,
            "body": body,
            "resolved": false,
            "reactions": [],
            "createdAt": created_at,
        }))
    }

    pub fn patch_comment(&self, target_type: &str, target_id: u64, cid: u64, body: Option<&str>, resolved: Option<bool>) -> Result<Option<Value>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        if let Some(b) = body {
            guard
                .execute(
                    "UPDATE comments SET body = ?1 WHERE id = ?2 AND target_type = ?3 AND target_id = ?4",
                    params![b, cid as i64, target_type, target_id as i64],
                )
                .map_err(|e| e.to_string())?;
        }
        if let Some(r) = resolved {
            guard
                .execute(
                    "UPDATE comments SET resolved = ?1 WHERE id = ?2 AND target_type = ?3 AND target_id = ?4",
                    params![r as i64, cid as i64, target_type, target_id as i64],
                )
                .map_err(|e| e.to_string())?;
        }
        guard
            .query_row(
                "SELECT id, sub_id, author_name, body, resolved, reactions_json, created_at FROM comments WHERE id = ?1 AND target_type = ?2 AND target_id = ?3",
                params![cid as i64, target_type, target_id as i64],
                |r| {
                    let reactions: Value = serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or(json!([]));
                    Ok(json!({
                        "id": r.get::<_, i64>(0)?,
                        "subId": r.get::<_, i64>(1)?,
                        "authorName": r.get::<_, String>(2)?,
                        "body": r.get::<_, String>(3)?,
                        "resolved": r.get::<_, i64>(4)? != 0,
                        "reactions": reactions,
                        "createdAt": r.get::<_, String>(6)?,
                    }))
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn delete_comment(&self, target_type: &str, target_id: u64, cid: u64) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute(
                "DELETE FROM comments WHERE id = ?1 AND target_type = ?2 AND target_id = ?3",
                params![cid as i64, target_type, target_id as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    // -----------------------------------------------------------------------
    // Attachments, Blobs, Storage Quota & Full-Text Search Index
    // -----------------------------------------------------------------------

    pub fn workspace_storage_used(&self, workspace_id: u64) -> Result<u64, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let total: i64 = guard
            .query_row(
                "SELECT COALESCE(SUM(size), 0) FROM attachments WHERE workspace_id = ?1",
                params![workspace_id as i64],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        Ok(total.max(0) as u64)
    }

    pub fn workspace_storage_quota(&self, workspace_id: u64) -> Result<u64, String> {
        let key = format!("quota_ws_{workspace_id}");
        Ok(self
            .get_meta(&key)?
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(DEFAULT_STORAGE_QUOTA_BYTES))
    }

    pub fn set_workspace_storage_quota(&self, workspace_id: u64, quota: u64) -> Result<(), String> {
        self.set_meta(&format!("quota_ws_{workspace_id}"), &quota.to_string())
    }

    pub fn put_blob(&self, blob_key: &str, bytes: &[u8]) -> Result<(), String> {
        if let Some(dir) = &self.blobs_dir {
            let dest = dir.join(blob_key);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let tmp = dir.join(format!(".tmp-{}", Uuid::new_v4()));
            fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
            fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
            Ok(())
        } else {
            let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
            guard
                .execute(
                    "INSERT OR REPLACE INTO blob_fallback (blob_key, data) VALUES (?1, ?2)",
                    params![blob_key, bytes],
                )
                .map_err(|e| e.to_string())?;
            Ok(())
        }
    }

    pub fn get_blob(&self, blob_key: &str) -> Result<Option<Vec<u8>>, String> {
        if let Some(dir) = &self.blobs_dir {
            let dest = dir.join(blob_key);
            match fs::read(&dest) {
                Ok(b) => Ok(Some(b)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.to_string()),
            }
        } else {
            let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
            guard
                .query_row(
                    "SELECT data FROM blob_fallback WHERE blob_key = ?1",
                    params![blob_key],
                    |r| r.get::<_, Vec<u8>>(0),
                )
                .optional()
                .map_err(|e| e.to_string())
        }
    }

    pub fn delete_blob(&self, blob_key: &str) -> Result<(), String> {
        if let Some(dir) = &self.blobs_dir {
            let dest = dir.join(blob_key);
            let _ = fs::remove_file(dest);
            Ok(())
        } else {
            let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
            guard
                .execute("DELETE FROM blob_fallback WHERE blob_key = ?1", params![blob_key])
                .map_err(|e| e.to_string())?;
            Ok(())
        }
    }

    pub fn save_attachment(
        &self,
        doc_id: u64,
        workspace_id: u64,
        name: &str,
        mime: &str,
        bytes: &[u8],
        extracted_text: Option<String>,
    ) -> Result<StoredAttachment, String> {
        let id = self.alloc_id()?;
        let sum = sha256_hex(bytes);
        let blob_key = format!("doc_{doc_id}/{id}_{}", sanitize_filename(name));
        self.put_blob(&blob_key, bytes)?;
        let created_at = chrono::Utc::now().to_rfc3339();
        let size = bytes.len() as u64;

        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO attachments (id, doc_id, workspace_id, name, mime, size, blob_key, sha256, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![id as i64, doc_id as i64, workspace_id as i64, name, mime, size as i64, blob_key, sum, created_at],
            )
            .map_err(|e| e.to_string())?;
        if let Some(ref txt) = extracted_text {
            guard
                .execute(
                    "INSERT OR REPLACE INTO attachment_text_index (attachment_id, doc_id, name, extracted_text) VALUES (?1, ?2, ?3, ?4)",
                    params![id as i64, doc_id as i64, name, txt],
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(StoredAttachment {
            meta: AttachmentMeta {
                id,
                doc_id,
                name: name.to_string(),
                mime: mime.to_string(),
                size,
                url: format!("/api/files/{id}"),
                extracted_text,
                created_at,
            },
            workspace_id,
            blob_key,
            sha256: sum,
        })
    }

    pub fn get_attachment(&self, id: u64) -> Result<Option<StoredAttachment>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT a.id, a.doc_id, a.workspace_id, a.name, a.mime, a.size, a.blob_key, a.sha256, a.created_at, i.extracted_text
                 FROM attachments a LEFT JOIN attachment_text_index i ON i.attachment_id = a.id
                 WHERE a.id = ?1",
                params![id as i64],
                |r| {
                    let aid = r.get::<_, i64>(0)? as u64;
                    Ok(StoredAttachment {
                        meta: AttachmentMeta {
                            id: aid,
                            doc_id: r.get::<_, i64>(1)? as u64,
                            name: r.get(3)?,
                            mime: r.get(4)?,
                            size: r.get::<_, i64>(5)? as u64,
                            url: format!("/api/files/{aid}"),
                            extracted_text: r.get(9)?,
                            created_at: r.get(8)?,
                        },
                        workspace_id: r.get::<_, i64>(2)? as u64,
                        blob_key: r.get(6)?,
                        sha256: r.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn delete_attachment(&self, id: u64) -> Result<bool, String> {
        let Some(att) = self.get_attachment(id)? else {
            return Ok(false);
        };
        let _ = self.delete_blob(&att.blob_key);
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute("DELETE FROM attachment_text_index WHERE attachment_id = ?1", params![id as i64])
            .map_err(|e| e.to_string())?;
        guard
            .execute("DELETE FROM attachments WHERE id = ?1", params![id as i64])
            .map_err(|e| e.to_string())?;
        Ok(true)
    }

    pub fn search_attachments(&self, q_lower: &str) -> Result<Vec<(u64, String, String)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let pat = format!("%{q_lower}%");
        let mut stmt = guard
            .prepare("SELECT doc_id, name, extracted_text FROM attachment_text_index WHERE lower(name) LIKE ?1 OR lower(extracted_text) LIKE ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![pat], |r| {
                Ok((r.get::<_, i64>(0)? as u64, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    // -----------------------------------------------------------------------
    // Org, Governance, Audit, Webhooks, Notification Channels, Surveys
    // -----------------------------------------------------------------------

    pub fn insert_audit_log(&self, workspace_id: u64, entry: &AuditLogEntry) -> Result<AuditLogEntry, String> {
        let id = if entry.id == 0 { self.alloc_id()? } else { entry.id };
        let created_at = if entry.created_at.is_empty() {
            chrono::Utc::now().to_rfc3339()
        } else {
            entry.created_at.clone()
        };
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO audit_logs (id, workspace_id, actor_id, actor_name, action, resource_type, resource_id, detail, ip, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id as i64,
                    workspace_id as i64,
                    entry.actor_id as i64,
                    entry.actor_name,
                    entry.action,
                    entry.resource_type,
                    entry.resource_id,
                    entry.detail,
                    entry.ip,
                    created_at
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(AuditLogEntry {
            id,
            created_at,
            ..entry.clone()
        })
    }

    pub fn list_audit_logs(&self, workspace_id: Option<u64>, limit: usize) -> Result<Vec<AuditLogEntry>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let cap = limit.clamp(1, 1000) as i64;
        let mut out = Vec::new();
        if let Some(ws) = workspace_id {
            let mut stmt = guard
                .prepare("SELECT id, actor_id, actor_name, action, resource_type, resource_id, detail, ip, created_at FROM audit_logs WHERE workspace_id = ?1 ORDER BY id DESC LIMIT ?2")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![ws as i64, cap], map_audit_row)
                .map_err(|e| e.to_string())?;
            out.extend(rows.flatten());
        } else {
            let mut stmt = guard
                .prepare("SELECT id, actor_id, actor_name, action, resource_type, resource_id, detail, ip, created_at FROM audit_logs ORDER BY id DESC LIMIT ?1")
                .map_err(|e| e.to_string())?;
            let rows = stmt.query_map(params![cap], map_audit_row).map_err(|e| e.to_string())?;
            out.extend(rows.flatten());
        }
        Ok(out)
    }

    pub fn get_security_policy(&self, workspace_id: u64) -> Result<(SecurityPolicy, Vec<DlpRule>), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let row: Option<(String, String)> = guard
            .query_row(
                "SELECT policy_json, dlp_rules_json FROM security_policies WHERE workspace_id = ?1",
                params![workspace_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((pjson, rjson)) = row {
            let p = serde_json::from_str(&pjson).unwrap_or_default();
            let rules = serde_json::from_str(&rjson).unwrap_or_default();
            Ok((p, rules))
        } else {
            Ok((
                SecurityPolicy {
                    require_mfa: false,
                    password_min_length: 8,
                    session_ttl_hours: 168,
                    allowed_domains: Vec::new(),
                    watermark_enabled: false,
                    dlp_enabled: true,
                },
                Vec::new(),
            ))
        }
    }

    pub fn set_security_policy(&self, workspace_id: u64, policy: &SecurityPolicy, rules: &[DlpRule]) -> Result<(), String> {
        let pjson = serde_json::to_string(policy).map_err(|e| e.to_string())?;
        let rjson = serde_json::to_string(rules).map_err(|e| e.to_string())?;
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO security_policies (workspace_id, policy_json, dlp_rules_json) VALUES (?1, ?2, ?3)
                 ON CONFLICT(workspace_id) DO UPDATE SET policy_json=excluded.policy_json, dlp_rules_json=excluded.dlp_rules_json",
                params![workspace_id as i64, pjson, rjson],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_webhooks(&self, workspace_id: u64) -> Result<Vec<WebhookConfig>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT id, name, url, events_json, enabled, secret, created_at FROM webhooks WHERE workspace_id = ?1 ORDER BY id DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![workspace_id as i64], |r| {
                Ok(WebhookConfig {
                    id: r.get::<_, i64>(0)? as u64,
                    name: r.get(1)?,
                    url: r.get(2)?,
                    events: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
                    enabled: r.get::<_, i64>(4)? != 0,
                    secret: r.get(5)?,
                    created_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn save_webhook(&self, workspace_id: u64, wh: &WebhookConfig) -> Result<(), String> {
        let ejson = serde_json::to_string(&wh.events).unwrap_or_else(|_| "[]".into());
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO webhooks (id, workspace_id, name, url, events_json, enabled, secret, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, url=excluded.url, events_json=excluded.events_json, enabled=excluded.enabled, secret=COALESCE(excluded.secret, webhooks.secret)",
                params![wh.id as i64, workspace_id as i64, wh.name, wh.url, ejson, wh.enabled as i64, wh.secret, wh.created_at],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_webhook(&self, workspace_id: u64, wid: u64) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute(
                "DELETE FROM webhooks WHERE id = ?1 AND workspace_id = ?2",
                params![wid as i64, workspace_id as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn record_webhook_delivery(&self, d: &WebhookDelivery) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO webhook_deliveries (id, webhook_id, event, status_code, success, latency_ms, delivered_at, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![d.id as i64, d.webhook_id as i64, d.event, d.status_code as i64, d.success as i64, d.latency_ms as i64, d.delivered_at, d.error],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_webhook_deliveries(&self, wid: u64) -> Result<Vec<WebhookDelivery>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT id, webhook_id, event, status_code, success, latency_ms, delivered_at, error FROM webhook_deliveries WHERE webhook_id = ?1 ORDER BY id DESC LIMIT 100")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![wid as i64], |r| {
                Ok(WebhookDelivery {
                    id: r.get::<_, i64>(0)? as u64,
                    webhook_id: r.get::<_, i64>(1)? as u64,
                    event: r.get(2)?,
                    status_code: r.get::<_, i64>(3)? as u16,
                    success: r.get::<_, i64>(4)? != 0,
                    latency_ms: r.get::<_, i64>(5)? as u64,
                    delivered_at: r.get(6)?,
                    error: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn list_notification_channels(&self, workspace_id: u64) -> Result<Vec<NotificationChannelConfig>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT id, kind, name, target, enabled, events_json FROM notification_channels WHERE workspace_id = ?1 ORDER BY id DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![workspace_id as i64], |r| {
                Ok(NotificationChannelConfig {
                    id: r.get::<_, i64>(0)? as u64,
                    kind: r.get(1)?,
                    name: r.get(2)?,
                    target: r.get(3)?,
                    enabled: r.get::<_, i64>(4)? != 0,
                    events: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn save_notification_channel(&self, workspace_id: u64, ch: &NotificationChannelConfig) -> Result<(), String> {
        let ejson = serde_json::to_string(&ch.events).unwrap_or_else(|_| "[]".into());
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO notification_channels (id, workspace_id, kind, name, target, enabled, events_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET kind=excluded.kind, name=excluded.name, target=excluded.target, enabled=excluded.enabled, events_json=excluded.events_json",
                params![ch.id as i64, workspace_id as i64, ch.kind, ch.name, ch.target, ch.enabled as i64, ejson],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_notification_channel(&self, workspace_id: u64, cid: u64) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute(
                "DELETE FROM notification_channels WHERE id = ?1 AND workspace_id = ?2",
                params![cid as i64, workspace_id as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    // Surveys
    pub fn get_survey(&self, id: u64) -> Result<Option<(SurveyDoc, String)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT id, doc_id, title, description, status, questions_json, public_token, updated_at FROM surveys WHERE id = ?1 OR doc_id = ?1",
                params![id as i64],
                |r| {
                    let qjson: String = r.get(5)?;
                    Ok((
                        SurveyDoc {
                            id: r.get::<_, i64>(0)? as u64,
                            doc_id: r.get::<_, i64>(1)? as u64,
                            title: r.get(2)?,
                            description: r.get(3)?,
                            status: r.get(4)?,
                            questions: serde_json::from_str(&qjson).unwrap_or_default(),
                            updated_at: r.get(7)?,
                        },
                        r.get::<_, String>(6)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn get_survey_by_token(&self, token: &str) -> Result<Option<SurveyDoc>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT id, doc_id, title, description, status, questions_json, updated_at FROM surveys WHERE public_token = ?1",
                params![token],
                |r| {
                    let qjson: String = r.get(5)?;
                    Ok(SurveyDoc {
                        id: r.get::<_, i64>(0)? as u64,
                        doc_id: r.get::<_, i64>(1)? as u64,
                        title: r.get(2)?,
                        description: r.get(3)?,
                        status: r.get(4)?,
                        questions: serde_json::from_str(&qjson).unwrap_or_default(),
                        updated_at: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn save_survey(&self, s: &SurveyDoc, token: &str) -> Result<(), String> {
        let qjson = serde_json::to_string(&s.questions).unwrap_or_else(|_| "[]".into());
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO surveys (id, doc_id, title, description, status, questions_json, public_token, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET title=excluded.title, description=excluded.description, status=excluded.status, questions_json=excluded.questions_json, public_token=excluded.public_token, updated_at=excluded.updated_at",
                params![s.id as i64, s.doc_id as i64, s.title, s.description, s.status, qjson, token, s.updated_at],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn add_survey_response(&self, sub: &SurveySubmission) -> Result<(), String> {
        let ajson = serde_json::to_string(&sub.answers).unwrap_or_else(|_| "{}".into());
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO survey_responses (id, survey_id, respondent, answers_json, submitted_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![sub.id as i64, sub.survey_id as i64, sub.respondent, ajson, sub.submitted_at],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_survey_responses(&self, survey_id: u64) -> Result<Vec<SurveySubmission>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT id, survey_id, respondent, answers_json, submitted_at FROM survey_responses WHERE survey_id = ?1 ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![survey_id as i64], |r| {
                Ok(SurveySubmission {
                    id: r.get::<_, i64>(0)? as u64,
                    survey_id: r.get::<_, i64>(1)? as u64,
                    respondent: r.get(2)?,
                    answers: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or(json!({})),
                    submitted_at: r.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    // -----------------------------------------------------------------------
    // Generic JSON metadata helpers for departments, groups, invitations, etc.
    // -----------------------------------------------------------------------

    pub fn list_departments(&self, ws_id: u64) -> Result<Vec<OrgDepartment>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT id, workspace_id, name, parent_id, member_ids_json FROM org_departments WHERE workspace_id = ?1 ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![ws_id as i64], |r| {
                Ok(OrgDepartment {
                    id: r.get::<_, i64>(0)? as u64,
                    workspace_id: r.get::<_, i64>(1)? as u64,
                    name: r.get(2)?,
                    parent_id: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                    member_ids: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn save_department(&self, dept: &OrgDepartment) -> Result<(), String> {
        let mjson = serde_json::to_string(&dept.member_ids).unwrap_or_else(|_| "[]".into());
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO org_departments (id, workspace_id, name, parent_id, member_ids_json)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, parent_id=excluded.parent_id, member_ids_json=excluded.member_ids_json",
                params![dept.id as i64, dept.workspace_id as i64, dept.name, dept.parent_id.map(|v| v as i64), mjson],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_department(&self, ws_id: u64, did: u64) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute(
                "DELETE FROM org_departments WHERE id = ?1 AND workspace_id = ?2",
                params![did as i64, ws_id as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn list_groups(&self, ws_id: u64) -> Result<Vec<OrgGroup>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT id, workspace_id, name, description, member_ids_json FROM org_groups WHERE workspace_id = ?1 ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![ws_id as i64], |r| {
                Ok(OrgGroup {
                    id: r.get::<_, i64>(0)? as u64,
                    workspace_id: r.get::<_, i64>(1)? as u64,
                    name: r.get(2)?,
                    description: r.get(3)?,
                    member_ids: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn save_group(&self, grp: &OrgGroup) -> Result<(), String> {
        let mjson = serde_json::to_string(&grp.member_ids).unwrap_or_else(|_| "[]".into());
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO org_groups (id, workspace_id, name, description, member_ids_json)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, description=excluded.description, member_ids_json=excluded.member_ids_json",
                params![grp.id as i64, grp.workspace_id as i64, grp.name, grp.description, mjson],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_group(&self, ws_id: u64, gid: u64) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute(
                "DELETE FROM org_groups WHERE id = ?1 AND workspace_id = ?2",
                params![gid as i64, ws_id as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn list_invitations(&self, ws_id: Option<u64>, email: Option<&str>) -> Result<Vec<OrgInvitation>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT id, workspace_id, email, name, role, department, status, invited_by, created_at FROM org_invitations ORDER BY id DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(OrgInvitation {
                    id: r.get::<_, i64>(0)? as u64,
                    workspace_id: r.get::<_, i64>(1)? as u64,
                    email: r.get(2)?,
                    name: r.get(3)?,
                    role: r.get(4)?,
                    department: r.get(5)?,
                    status: r.get(6)?,
                    invited_by: r.get::<_, i64>(7)? as u64,
                    created_at: r.get(8)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows
            .flatten()
            .filter(|inv| ws_id.is_none_or(|w| inv.workspace_id == w))
            .filter(|inv| email.is_none_or(|e| inv.email.eq_ignore_ascii_case(e)))
            .collect())
    }

    pub fn save_invitation(&self, inv: &OrgInvitation) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO org_invitations (id, workspace_id, email, name, role, department, status, invited_by, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET status=excluded.status, role=excluded.role",
                params![inv.id as i64, inv.workspace_id as i64, inv.email, inv.name, inv.role, inv.department, inv.status, inv.invited_by as i64, inv.created_at],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_invitation(&self, ws_id: u64, iid: u64) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute(
                "DELETE FROM org_invitations WHERE id = ?1 AND workspace_id = ?2",
                params![iid as i64, ws_id as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    // -----------------------------------------------------------------------
    // Enterprise IAM, Storage Metadata & Retention Helpers
    // -----------------------------------------------------------------------

    pub fn list_all_users(&self) -> Result<Vec<UserRecord>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare(
                "SELECT id, email, name, title, department, initials, password_hash, role, created_at FROM users ORDER BY id ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(UserRecord {
                    user: User {
                        id: r.get::<_, i64>(0)? as u64,
                        email: r.get(1)?,
                        name: r.get(2)?,
                        title: r.get(3)?,
                        department: r.get(4)?,
                        initials: r.get(5)?,
                        created_at: r.get(8)?,
                    },
                    password_hash: r.get(6)?,
                    role: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn update_user_profile(
        &self,
        uid: u64,
        email: &str,
        name: &str,
        title: &str,
        department: &str,
    ) -> Result<(), String> {
        let email_norm = email.trim().to_ascii_lowercase();
        let initials: String = name.chars().take(1).collect();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "UPDATE users SET email = ?1, name = ?2, title = ?3, department = ?4, initials = ?5 WHERE id = ?6",
                params![email_norm, name, title, department, initials, uid as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_user(&self, uid: u64) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let _ = guard.execute("DELETE FROM sessions WHERE user_id = ?1", params![uid as i64]);
        let _ = guard.execute(
            "DELETE FROM scim_users_meta WHERE user_id = ?1",
            params![uid as i64],
        );
        let _ = guard.execute(
            "DELETE FROM webauthn_credentials WHERE user_id = ?1",
            params![uid as i64],
        );
        let n = guard
            .execute("DELETE FROM users WHERE id = ?1", params![uid as i64])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn revoke_all_user_sessions(&self, user_id: u64) -> Result<usize, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute(
                "DELETE FROM sessions WHERE user_id = ?1",
                params![user_id as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_attachment_record(
        &self,
        doc_id: u64,
        workspace_id: u64,
        name: &str,
        mime: &str,
        size: u64,
        blob_key: &str,
        sha256: &str,
        extracted_text: Option<String>,
    ) -> Result<StoredAttachment, String> {
        let id = self.alloc_id()?;
        let created_at = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO attachments (id, doc_id, workspace_id, name, mime, size, blob_key, sha256, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id as i64,
                    doc_id as i64,
                    workspace_id as i64,
                    name,
                    mime,
                    size as i64,
                    blob_key,
                    sha256,
                    created_at
                ],
            )
            .map_err(|e| e.to_string())?;
        if let Some(ref txt) = extracted_text {
            guard
                .execute(
                    "INSERT OR REPLACE INTO attachment_text_index (attachment_id, doc_id, name, extracted_text) VALUES (?1, ?2, ?3, ?4)",
                    params![id as i64, doc_id as i64, name, txt],
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(StoredAttachment {
            meta: AttachmentMeta {
                id,
                doc_id,
                name: name.to_string(),
                mime: mime.to_string(),
                size,
                url: format!("/api/files/{id}"),
                extracted_text,
                created_at,
            },
            workspace_id,
            blob_key: blob_key.to_string(),
            sha256: sha256.to_string(),
        })
    }

    pub fn delete_attachment_record(&self, id: u64) -> Result<Option<String>, String> {
        let Some(att) = self.get_attachment(id)? else {
            return Ok(None);
        };
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "DELETE FROM attachment_text_index WHERE attachment_id = ?1",
                params![id as i64],
            )
            .map_err(|e| e.to_string())?;
        guard
            .execute("DELETE FROM attachments WHERE id = ?1", params![id as i64])
            .map_err(|e| e.to_string())?;
        Ok(Some(att.blob_key))
    }

    pub fn make_blob_key(&self, doc_id: u64, name: &str) -> Result<String, String> {
        let seq = self.alloc_id()?;
        Ok(format!("doc_{doc_id}/{seq}_{}", sanitize_filename(name)))
    }

    pub fn purge_expired_sessions(&self) -> Result<usize, String> {
        let now_ts = chrono::Utc::now().timestamp();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute("DELETE FROM sessions WHERE expires_at <= ?1", params![now_ts])
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn purge_expired_tokens_and_challenges(&self) -> Result<usize, String> {
        let now_ts = chrono::Utc::now().timestamp();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n1 = guard
            .execute(
                "DELETE FROM password_reset_tokens WHERE expires_at <= ?1 OR used = 1",
                params![now_ts],
            )
            .map_err(|e| e.to_string())?;
        let n2 = guard
            .execute("DELETE FROM oidc_states WHERE expires_at <= ?1", params![now_ts])
            .map_err(|e| e.to_string())?;
        let n3 = guard
            .execute(
                "DELETE FROM webauthn_challenges WHERE expires_at <= ?1",
                params![now_ts],
            )
            .map_err(|e| e.to_string())?;
        let n4 = guard
            .execute("DELETE FROM mfa_challenges WHERE expires_at <= ?1", params![now_ts])
            .map_err(|e| e.to_string())?;
        Ok(n1 + n2 + n3 + n4)
    }

    pub fn purge_old_audit_logs(&self, cutoff_rfc3339: &str) -> Result<usize, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute(
                "DELETE FROM audit_logs WHERE created_at < ?1",
                params![cutoff_rfc3339],
            )
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn purge_expired_trashed_docs(&self, cutoff_rfc3339: &str) -> Result<Vec<u64>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare(
                "SELECT id FROM doc_meta WHERE trashed = 1 AND deleted_at IS NOT NULL AND deleted_at <> '' AND deleted_at < ?1",
            )
            .map_err(|e| e.to_string())?;
        let ids: Vec<u64> = stmt
            .query_map(params![cutoff_rfc3339], |r| Ok(r.get::<_, i64>(0)? as u64))
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        drop(stmt);

        for id in &ids {
            let i = *id as i64;
            let _ = guard.execute("DELETE FROM doc_meta WHERE id = ?1", params![i]);
            let _ = guard.execute("DELETE FROM doc_contents WHERE doc_id = ?1", params![i]);
            let _ = guard.execute("DELETE FROM doc_ops WHERE doc_id = ?1", params![i]);
            let _ = guard.execute("DELETE FROM doc_snapshots WHERE doc_id = ?1", params![i]);
            let _ = guard.execute("DELETE FROM doc_heads WHERE doc_id = ?1", params![i]);
            let _ = guard.execute("DELETE FROM doc_version_entries WHERE doc_id = ?1", params![i]);
            let _ = guard.execute("DELETE FROM sheets WHERE doc_id = ?1", params![i]);
            let _ = guard.execute("DELETE FROM bases WHERE doc_id = ?1", params![i]);
            let _ = guard.execute("DELETE FROM slides WHERE doc_id = ?1", params![i]);
            let _ = guard.execute("DELETE FROM boards WHERE doc_id = ?1", params![i]);
        }
        Ok(ids)
    }

    // -----------------------------------------------------------------------
    // .tar.gz Backup Export & SHA-256 Verified Restore
    // -----------------------------------------------------------------------

    pub fn export_backup_to_path(&self, out_path: &Path) -> Result<BackupManifest, String> {
        if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| format!("create backup parent dir: {e}"))?;
        }
        let stage_tmp = out_path.with_extension("tar.gz.tmp");

        let (tables_data, blobs_list) = {
            let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
            let mut stmt = guard
                .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name ASC")
                .map_err(|e| e.to_string())?;
            let table_names: Vec<String> = stmt
                .query_map([], |r| r.get(0))
                .map_err(|e| e.to_string())?
                .flatten()
                .collect();

            let mut tables_data = Vec::with_capacity(table_names.len());
            for tbl in table_names {
                // Project shares and agent capabilities are instance-local.
                if local_authorization_table(&tbl) {
                    continue;
                }
                validate_sql_ident(&tbl)?;
                let mut col_stmt = guard
                    .prepare(&format!("PRAGMA table_info(\"{tbl}\")"))
                    .map_err(|e| e.to_string())?;
                let cols: Vec<String> = col_stmt
                    .query_map([], |r| r.get(1))
                    .map_err(|e| e.to_string())?
                    .flatten()
                    .collect();

                let mut row_stmt = guard
                    .prepare(&format!("SELECT * FROM \"{tbl}\""))
                    .map_err(|e| e.to_string())?;
                let mut rows_buf = Vec::new();
                let mut row_count = 0u64;
                let mut rows_iter = row_stmt.query([]).map_err(|e| e.to_string())?;
                while let Some(row) = rows_iter.next().map_err(|e| e.to_string())? {
                    let mut obj = serde_json::Map::new();
                    for (idx, col_name) in cols.iter().enumerate() {
                        let vref = row.get_ref(idx).map_err(|e| e.to_string())?;
                        obj.insert(col_name.clone(), sql_ref_to_json(vref));
                    }
                    let line = serde_json::to_string(&Value::Object(obj)).map_err(|e| e.to_string())?;
                    rows_buf.extend_from_slice(line.as_bytes());
                    rows_buf.push(b'\n');
                    row_count += 1;
                }
                tables_data.push((tbl, row_count, rows_buf));
            }

            let mut blobs_list: Vec<(String, Vec<u8>)> = Vec::new();
            if let Some(dir) = &self.blobs_dir {
                collect_dir_blobs(dir, dir, &mut blobs_list)?;
            } else {
                let mut bstmt = guard
                    .prepare("SELECT blob_key, data FROM blob_fallback ORDER BY blob_key ASC")
                    .map_err(|e| e.to_string())?;
                let brows = bstmt
                    .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))
                    .map_err(|e| e.to_string())?;
                for b in brows.flatten() {
                    blobs_list.push(b);
                }
            }
            blobs_list.sort_by(|a, b| a.0.cmp(&b.0));
            (tables_data, blobs_list)
        };

        let mut manifest = BackupManifest {
            version: BACKUP_FORMAT_VERSION,
            created_at: chrono::Utc::now().to_rfc3339(),
            tables: Vec::with_capacity(tables_data.len()),
            blob_count: blobs_list.len(),
            sha256: BTreeMap::new(),
        };

        {
            let file = fs::File::create(&stage_tmp).map_err(|e| format!("create archive: {e}"))?;
            let gz = GzEncoder::new(file, Compression::default());
            let mut tar = Builder::new(gz);

            for (tbl, row_count, bytes) in &tables_data {
                let entry = format!("tables/{tbl}.jsonl");
                let sum = sha256_hex(bytes);
                append_tar_bytes(&mut tar, &entry, bytes)?;
                manifest.tables.push(TableManifest {
                    name: tbl.clone(),
                    row_count: *row_count,
                    entry: entry.clone(),
                    sha256: sum.clone(),
                });
                manifest.sha256.insert(entry, sum);
            }

            for (key, bytes) in &blobs_list {
                validate_archive_rel_path(key)?;
                let entry = format!("blobs/{key}");
                let sum = sha256_hex(bytes);
                append_tar_bytes(&mut tar, &entry, bytes)?;
                manifest.sha256.insert(entry, sum);
            }

            let manifest_bytes =
                serde_json::to_vec_pretty(&manifest).map_err(|e| format!("encode manifest: {e}"))?;
            append_tar_bytes(&mut tar, "manifest.json", &manifest_bytes)?;
            let gz = tar.into_inner().map_err(|e| format!("finish tar: {e}"))?;
            let mut file = gz.finish().map_err(|e| format!("finish gzip: {e}"))?;
            file.flush().map_err(|e| e.to_string())?;
        }

        fs::rename(&stage_tmp, out_path).map_err(|e| format!("finalize backup: {e}"))?;
        Ok(manifest)
    }

    pub fn restore_backup_from_path(&self, archive_path: &Path) -> Result<BackupManifest, String> {
        let file = fs::File::open(archive_path).map_err(|e| format!("open archive: {e}"))?;
        let gz = GzDecoder::new(file);
        let mut archive = Archive::new(gz);

        let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for item in archive.entries().map_err(|e| format!("read tar: {e}"))? {
            let mut entry = item.map_err(|e| format!("tar entry: {e}"))?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let path = entry
                .path()
                .map_err(|e| format!("entry path: {e}"))?
                .to_string_lossy()
                .replace('\\', "/");
            let clean = path.trim_start_matches("./").to_string();
            validate_archive_rel_path(&clean)?;

            let size = entry.size();
            if clean == "manifest.json" && size > MAX_MANIFEST_BYTES {
                return Err("manifest.json exceeds safety limit".into());
            }
            if size > MAX_ENTRY_BYTES {
                return Err(format!("archive entry {clean} exceeds size cap"));
            }
            let mut buf = Vec::with_capacity(size.min(4 * 1024 * 1024) as usize);
            entry
                .by_ref()
                .take(MAX_ENTRY_BYTES + 1)
                .read_to_end(&mut buf)
                .map_err(|e| format!("read entry {clean}: {e}"))?;
            entries.insert(clean, buf);
        }

        let manifest_bytes = entries
            .get("manifest.json")
            .ok_or_else(|| "archive missing manifest.json".to_string())?;
        let manifest: BackupManifest =
            serde_json::from_slice(manifest_bytes).map_err(|e| format!("invalid manifest.json: {e}"))?;
        if manifest.version != BACKUP_FORMAT_VERSION {
            return Err(format!("unsupported backup version {}", manifest.version));
        }

        // Verify SHA-256 of every declared entry BEFORE touching SQLite or blobs!
        for (entry_name, expected_sum) in &manifest.sha256 {
            let data = entries
                .get(entry_name)
                .ok_or_else(|| format!("missing archive entry {entry_name}"))?;
            let actual_sum = sha256_hex(data);
            if !actual_sum.eq_ignore_ascii_case(expected_sum) {
                return Err(format!(
                    "checksum mismatch for {entry_name}: expected {expected_sum}, got {actual_sum}"
                ));
            }
        }
        for tm in &manifest.tables {
            validate_sql_ident(&tm.name)?;
            let data = entries
                .get(&tm.entry)
                .ok_or_else(|| format!("missing table entry {}", tm.entry))?;
            let actual_sum = sha256_hex(data);
            if !actual_sum.eq_ignore_ascii_case(&tm.sha256) {
                return Err(format!("table checksum mismatch for {}", tm.name));
            }
        }

        // Apply database restore atomically inside a single transaction
        {
            let mut guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
            let tx = guard.transaction().map_err(|e| e.to_string())?;

            // A restore can remove grants but must never turn a protected
            // workspace back into the legacy, instance-wide shared snapshot.
            let protected: Vec<u64> = {
                let mut stmt = tx
                    .prepare("SELECT value FROM kv_meta WHERE key GLOB 'team:protected:*'")
                    .map_err(|e| e.to_string())?;
                let entries = stmt
                    .query_map([], |r| r.get::<_, String>(0))
                    .map_err(|e| e.to_string())?;
                entries
                    .map(|id| id.map_err(|e| e.to_string())?.parse::<u64>().map_err(|e| e.to_string()))
                    .collect::<Result<_, _>>()?
            };

            // Clear all existing user tables
            let existing_tables: Vec<String> = {
                let mut stmt = tx
                    .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([], |r| r.get::<_, String>(0))
                    .map_err(|e| e.to_string())?;
                rows.flatten().collect()
            };
            for tbl in existing_tables {
                validate_sql_ident(&tbl)?;
                tx.execute(&format!("DELETE FROM \"{tbl}\""), [])
                    .map_err(|e| format!("clear table {tbl}: {e}"))?;
            }

            for tm in &manifest.tables {
                // Rows from older archives cannot authorize a new instance.
                // Keep the tables empty after clearing the destination above.
                if local_authorization_table(&tm.name) {
                    continue;
                }
                let raw = entries
                    .get(&tm.entry)
                    .ok_or_else(|| format!("missing table {}", tm.entry))?;
                let reader = BufReader::new(raw.as_slice());
                let mut col_stmt = tx
                    .prepare(&format!("PRAGMA table_info(\"{}\")", tm.name))
                    .map_err(|e| e.to_string())?;
                let table_cols: Vec<String> = col_stmt
                    .query_map([], |r| r.get(1))
                    .map_err(|e| e.to_string())?
                    .flatten()
                    .collect();
                drop(col_stmt);
                if table_cols.is_empty() {
                    continue;
                }

                for line in reader.lines() {
                    let line = line.map_err(|e| e.to_string())?;
                    if line.trim().is_empty() {
                        continue;
                    }
                    let obj: serde_json::Map<String, Value> =
                        serde_json::from_str(&line).map_err(|e| format!("jsonl {}: {e}", tm.name))?;
                    let cols_to_insert: Vec<String> = table_cols
                        .iter()
                        .filter(|c| obj.contains_key(*c))
                        .cloned()
                        .collect();
                    if cols_to_insert.is_empty() {
                        continue;
                    }
                    let col_list = cols_to_insert
                        .iter()
                        .map(|c| format!("\"{c}\""))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let placeholders = (1..=cols_to_insert.len())
                        .map(|i| format!("?{i}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let sql = format!(
                        "INSERT INTO \"{}\" ({col_list}) VALUES ({placeholders})",
                        tm.name
                    );
                    let mut values: Vec<SqlValue> = Vec::with_capacity(cols_to_insert.len());
                    for c in &cols_to_insert {
                        values.push(json_to_sql_value(obj.get(c).unwrap_or(&Value::Null))?);
                    }
                    let refs: Vec<&dyn rusqlite::ToSql> =
                        values.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
                    tx.execute(&sql, refs.as_slice())
                        .map_err(|e| format!("restore row into {}: {e}", tm.name))?;
                }
            }

            // Raw SQLite archives bypass the cloud migration reader. Remove
            // all imported activation and deployment authority inside this tx.
            let project_json: Option<String> = tx.query_row(
                "SELECT state_json FROM project_state WHERE id=1", [], |row| row.get(0),
            ).optional().map_err(|e|e.to_string())?;
            if let Some(raw) = project_json {
                let mut projects = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                openlark_core::hub::teams::sanitize_projects(&mut projects);
                tx.execute("UPDATE project_state SET state_json=?1 WHERE id=1",
                    [serde_json::to_string(&projects).map_err(|e|e.to_string())?])
                    .map_err(|e|e.to_string())?;
            }

            for workspace in protected {
                tx.execute(
                    "INSERT INTO kv_meta(key,value) VALUES (?1,?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![format!("team:protected:{workspace}"), workspace.to_string()],
                )
                .map_err(|e| e.to_string())?;
            }

            Self::remove_legacy_reset_mail(&tx)?;
            tx.commit().map_err(|e| e.to_string())?;
        }

        // Restore blobs to disk if blobs_dir is configured
        if let Some(dir) = &self.blobs_dir {
            if dir.exists() {
                let _ = fs::remove_dir_all(dir);
            }
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            for (entry_name, bytes) in &entries {
                if let Some(rel) = entry_name.strip_prefix("blobs/") {
                    validate_archive_rel_path(rel)?;
                    self.put_blob(rel, bytes)?;
                }
            }
        }

        self.reconcile_next_id()?;
        Ok(manifest)
    }
}

fn map_audit_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AuditLogEntry> {
    Ok(AuditLogEntry {
        id: r.get::<_, i64>(0)? as u64,
        actor_id: r.get::<_, i64>(1)? as u64,
        actor_name: r.get(2)?,
        action: r.get(3)?,
        resource_type: r.get(4)?,
        resource_id: r.get(5)?,
        detail: r.get(6)?,
        ip: r.get(7)?,
        created_at: r.get(8)?,
    })
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "file.bin".into()
    } else {
        cleaned
    }
}

fn local_authorization_table(name: &str) -> bool {
    name.eq_ignore_ascii_case("ol_agent_grants") || name.eq_ignore_ascii_case("team_memberships")
}

fn validate_sql_ident(ident: &str) -> Result<(), String> {
    if ident.is_empty()
        || !ident
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(format!("unsafe SQL identifier: {ident}"));
    }
    Ok(())
}

fn validate_archive_rel_path(p: &str) -> Result<(), String> {
    if p.is_empty() || p.starts_with('/') || p.contains('\\') {
        return Err(format!("invalid archive path: {p}"));
    }
    for seg in p.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(format!("unsafe archive path segment in: {p}"));
        }
    }
    Ok(())
}

fn collect_dir_blobs(root: &Path, cur: &Path, out: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    if !cur.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(cur).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with(".tmp-") {
            continue;
        }
        if path.is_dir() {
            collect_dir_blobs(root, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = fs::read(&path).map_err(|e| e.to_string())?;
            out.push((rel, bytes));
        }
    }
    Ok(())
}

fn append_tar_bytes<W: Write>(tar: &mut Builder<W>, path: &str, bytes: &[u8]) -> Result<(), String> {
    let mut header = Header::new_gnu();
    header.set_size(bytes.len() as u64);
    header.set_mode(0o644);
    header.set_mtime(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    );
    header.set_cksum();
    tar.append_data(&mut header, path, bytes)
        .map_err(|e| format!("tar append {path}: {e}"))
}

fn sql_ref_to_json(val: ValueRef<'_>) -> Value {
    match val {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => json!({ "__blob_b64__": B64.encode(b) }),
    }
}

fn json_to_sql_value(val: &Value) -> Result<SqlValue, String> {
    match val {
        Value::Null => Ok(SqlValue::Null),
        Value::Bool(b) => Ok(SqlValue::Integer(if *b { 1 } else { 0 })),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(SqlValue::Integer(i))
            } else if let Some(u) = n.as_u64() {
                Ok(SqlValue::Integer(u as i64))
            } else if let Some(f) = n.as_f64() {
                Ok(SqlValue::Real(f))
            } else {
                Ok(SqlValue::Null)
            }
        }
        Value::String(s) => Ok(SqlValue::Text(s.clone())),
        Value::Object(map) => {
            if let Some(Value::String(b64)) = map.get("__blob_b64__") {
                let bytes = B64
                    .decode(b64)
                    .map_err(|e| format!("decode blob base64: {e}"))?;
                Ok(SqlValue::Blob(bytes))
            } else {
                Ok(SqlValue::Text(serde_json::to_string(val).unwrap_or_default()))
            }
        }
        Value::Array(_) => Ok(SqlValue::Text(serde_json::to_string(val).unwrap_or_default())),
    }
}

pub fn compute_sha256_file(path: &Path) -> Result<String, String> {
    let mut f = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

impl Db {
    pub fn get_user_extra(&self, user_id: u64, col: &str) -> Result<Value, String> {
        validate_sql_ident(col)?;
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let raw: Option<String> = guard
            .query_row(
                &format!("SELECT \"{col}\" FROM user_extras WHERE user_id = ?1"),
                params![user_id as i64],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(raw
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null))
    }

    pub fn set_user_extra(&self, user_id: u64, col: &str, val: &Value) -> Result<(), String> {
        validate_sql_ident(col)?;
        let json_str = serde_json::to_string(val).map_err(|e| e.to_string())?;
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT OR IGNORE INTO user_extras (user_id) VALUES (?1)",
                params![user_id as i64],
            )
            .map_err(|e| e.to_string())?;
        guard
            .execute(
                &format!("UPDATE user_extras SET \"{col}\" = ?1 WHERE user_id = ?2"),
                params![json_str, user_id as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_table_json_col(&self, table: &str, id_col: &str, id: u64, col: &str) -> Result<Value, String> {
        validate_sql_ident(table)?;
        validate_sql_ident(id_col)?;
        validate_sql_ident(col)?;
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let raw: Option<String> = guard
            .query_row(
                &format!("SELECT \"{col}\" FROM \"{table}\" WHERE \"{id_col}\" = ?1"),
                params![id as i64],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(raw
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null))
    }

    pub fn set_table_json_col(&self, table: &str, id_col: &str, id: u64, col: &str, val: &Value) -> Result<(), String> {
        validate_sql_ident(table)?;
        validate_sql_ident(id_col)?;
        validate_sql_ident(col)?;
        let json_str = serde_json::to_string(val).map_err(|e| e.to_string())?;
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                &format!("UPDATE \"{table}\" SET \"{col}\" = ?1 WHERE \"{id_col}\" = ?2"),
                params![json_str, id as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn save_conditional_op(&self, request_id: &str, doc_id: u64, status: &str, result: &Value) -> Result<(), String> {
        let now = chrono::Utc::now().to_rfc3339();
        let rjson = serde_json::to_string(result).unwrap_or_else(|_| "{}".into());
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO conditional_ops (request_id, doc_id, status, result_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(request_id) DO UPDATE SET status=excluded.status, result_json=excluded.result_json",
                params![request_id, doc_id as i64, status, rjson, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_conditional_op(&self, request_id: &str, doc_id: u64) -> Result<Option<(String, Value)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let row: Option<(String, String)> = guard
            .query_row(
                "SELECT status, result_json FROM conditional_ops WHERE request_id = ?1 AND doc_id = ?2",
                params![request_id, doc_id as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(row.map(|(st, rj)| (st, serde_json::from_str(&rj).unwrap_or(json!({})))))
    }

    pub fn set_wiki_grant(&self, space_id: u64, subject_type: &str, subject_id: u64, role: &str) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        if role.is_empty() || role == "none" {
            guard
                .execute(
                    "DELETE FROM wiki_grants WHERE space_id = ?1 AND subject_type = ?2 AND subject_id = ?3",
                    params![space_id as i64, subject_type, subject_id as i64],
                )
                .map_err(|e| e.to_string())?;
        } else {
            guard
                .execute(
                    "INSERT INTO wiki_grants (space_id, subject_type, subject_id, role) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(space_id, subject_type, subject_id) DO UPDATE SET role=excluded.role",
                    params![space_id as i64, subject_type, subject_id as i64, role],
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn list_wiki_grants(&self, space_id: u64) -> Result<Vec<Value>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT subject_type, subject_id, role FROM wiki_grants WHERE space_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![space_id as i64], |r| {
                Ok(json!({
                    "subjectType": r.get::<_, String>(0)?,
                    "subjectId": r.get::<_, i64>(1)?,
                    "role": r.get::<_, String>(2)?,
                }))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn delete_wiki_space(&self, space_id: u64) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let _ = guard.execute("DELETE FROM wiki_grants WHERE space_id = ?1", params![space_id as i64]);
        let n = guard
            .execute("DELETE FROM wiki_spaces WHERE id = ?1", params![space_id as i64])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn delete_workspace(&self, ws_id: u64) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let n = guard
            .execute("DELETE FROM workspaces WHERE id = ?1", params![ws_id as i64])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn list_attachments_for_workspace(&self, ws_id: u64) -> Result<Vec<StoredAttachment>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare(
                "SELECT a.id, a.doc_id, a.workspace_id, a.name, a.mime, a.size, a.blob_key, a.sha256, a.created_at, i.extracted_text
                 FROM attachments a LEFT JOIN attachment_text_index i ON i.attachment_id = a.id
                 WHERE a.workspace_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![ws_id as i64], |r| {
                let aid = r.get::<_, i64>(0)? as u64;
                Ok(StoredAttachment {
                    meta: AttachmentMeta {
                        id: aid,
                        doc_id: r.get::<_, i64>(1)? as u64,
                        name: r.get(3)?,
                        mime: r.get(4)?,
                        size: r.get::<_, i64>(5)? as u64,
                        url: format!("/api/files/{aid}"),
                        extracted_text: r.get(9)?,
                        created_at: r.get(8)?,
                    },
                    workspace_id: r.get::<_, i64>(2)? as u64,
                    blob_key: r.get(6)?,
                    sha256: r.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn upsert_attachment_index(&self, attachment_id: u64, doc_id: u64, name: &str, extracted_text: &str) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT OR REPLACE INTO attachment_text_index (attachment_id, doc_id, name, extracted_text) VALUES (?1, ?2, ?3, ?4)",
                params![attachment_id as i64, doc_id as i64, name, extracted_text],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // OpenPencil Designs, Version History, Doc Backlinks & Built-in AI Harness
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn create_design(
        &self,
        workspace_id: u64,
        owner_id: u64,
        title: &str,
        op_json: &str,
        text_index: &str,
        page_count: usize,
        node_count: usize,
        created_by: &str,
        summary: &str,
    ) -> Result<DesignRecord, String> {
        let id = self.alloc_id()?;
        let ver_id = self.alloc_id()?;
        let now = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO designs (id, workspace_id, owner_id, title, op_json, text_index, version, page_count, node_count, created_by, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9, ?10, ?10)",
                params![
                    id as i64,
                    workspace_id as i64,
                    owner_id as i64,
                    title,
                    op_json,
                    text_index,
                    page_count as i64,
                    node_count as i64,
                    created_by,
                    now
                ],
            )
            .map_err(|e| format!("insert design: {e}"))?;
        guard
            .execute(
                "INSERT INTO design_versions (id, design_id, version, title, op_json, author_name, summary, created_at)
                 VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7)",
                params![
                    ver_id as i64,
                    id as i64,
                    title,
                    op_json,
                    created_by,
                    summary,
                    now
                ],
            )
            .map_err(|e| format!("insert initial design version: {e}"))?;
        Ok(DesignRecord {
            id,
            workspace_id,
            owner_id,
            title: title.to_string(),
            op_json: op_json.to_string(),
            version: 1,
            created_by: created_by.to_string(),
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn list_designs(&self, workspace_id: Option<u64>) -> Result<Vec<DesignSummary>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut out = Vec::new();
        if let Some(ws_id) = workspace_id {
            let mut stmt = guard
                .prepare(
                    "SELECT id, workspace_id, owner_id, title, version, page_count, node_count, created_by, created_at, updated_at
                     FROM designs WHERE workspace_id = ?1 ORDER BY updated_at DESC, id DESC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![ws_id as i64], row_to_design_summary)
                .map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                out.push(r);
            }
        } else {
            let mut stmt = guard
                .prepare(
                    "SELECT id, workspace_id, owner_id, title, version, page_count, node_count, created_by, created_at, updated_at
                     FROM designs ORDER BY updated_at DESC, id DESC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], row_to_design_summary)
                .map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                out.push(r);
            }
        }
        Ok(out)
    }

    pub fn get_design(&self, id: u64) -> Result<Option<DesignRecord>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT id, workspace_id, owner_id, title, op_json, version, created_by, created_at, updated_at
                 FROM designs WHERE id = ?1",
                params![id as i64],
                |r| {
                    Ok(DesignRecord {
                        id: r.get::<_, i64>(0)? as u64,
                        workspace_id: r.get::<_, i64>(1)? as u64,
                        owner_id: r.get::<_, i64>(2)? as u64,
                        title: r.get(3)?,
                        op_json: r.get(4)?,
                        version: r.get::<_, i64>(5)? as u64,
                        created_by: r.get(6)?,
                        created_at: r.get(7)?,
                        updated_at: r.get(8)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_design(
        &self,
        id: u64,
        title: &str,
        op_json: &str,
        text_index: &str,
        page_count: usize,
        node_count: usize,
        author_name: &str,
        summary: &str,
    ) -> Result<Option<DesignRecord>, String> {
        let ver_id = self.alloc_id()?;
        let now = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let existing: Option<(u64, u64, u64, String, String)> = guard
            .query_row(
                "SELECT workspace_id, owner_id, version, created_by, created_at FROM designs WHERE id = ?1",
                params![id as i64],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)? as u64,
                        r.get::<_, i64>(1)? as u64,
                        r.get::<_, i64>(2)? as u64,
                        r.get(3)?,
                        r.get(4)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((workspace_id, owner_id, cur_ver, created_by, created_at)) = existing else {
            return Ok(None);
        };
        let next_ver = cur_ver + 1;
        guard
            .execute(
                "UPDATE designs SET title = ?1, op_json = ?2, text_index = ?3, version = ?4, page_count = ?5, node_count = ?6, updated_at = ?7 WHERE id = ?8",
                params![
                    title,
                    op_json,
                    text_index,
                    next_ver as i64,
                    page_count as i64,
                    node_count as i64,
                    now,
                    id as i64
                ],
            )
            .map_err(|e| format!("update design: {e}"))?;
        guard
            .execute(
                "INSERT INTO design_versions (id, design_id, version, title, op_json, author_name, summary, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    ver_id as i64,
                    id as i64,
                    next_ver as i64,
                    title,
                    op_json,
                    author_name,
                    summary,
                    now
                ],
            )
            .map_err(|e| format!("insert design version: {e}"))?;
        Ok(Some(DesignRecord {
            id,
            workspace_id,
            owner_id,
            title: title.to_string(),
            op_json: op_json.to_string(),
            version: next_ver,
            created_by,
            created_at,
            updated_at: now,
        }))
    }

    pub fn delete_design(&self, id: u64) -> Result<bool, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let _ = guard.execute("DELETE FROM design_versions WHERE design_id = ?1", params![id as i64]);
        let _ = guard.execute("DELETE FROM design_doc_refs WHERE design_id = ?1", params![id as i64]);
        let n = guard
            .execute("DELETE FROM designs WHERE id = ?1", params![id as i64])
            .map_err(|e| e.to_string())?;
        Ok(n > 0)
    }

    pub fn list_design_versions(&self, design_id: u64) -> Result<Vec<DesignVersionSummary>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare(
                "SELECT id, design_id, version, title, author_name, summary, created_at
                 FROM design_versions WHERE design_id = ?1 ORDER BY version DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![design_id as i64], |r| {
                Ok(DesignVersionSummary {
                    id: r.get::<_, i64>(0)? as u64,
                    design_id: r.get::<_, i64>(1)? as u64,
                    version: r.get::<_, i64>(2)? as u64,
                    title: r.get(3)?,
                    author_name: r.get(4)?,
                    summary: r.get(5)?,
                    created_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn get_design_version(
        &self,
        design_id: u64,
        version: u64,
    ) -> Result<Option<(String, String)>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT title, op_json FROM design_versions WHERE design_id = ?1 AND version = ?2",
                params![design_id as i64, version as i64],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn search_designs(&self, query: &str) -> Result<Vec<(DesignSummary, String)>, String> {
        let q = query.trim().to_ascii_lowercase();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare(
                "SELECT id, workspace_id, owner_id, title, version, page_count, node_count, created_by, created_at, updated_at, text_index
                 FROM designs ORDER BY updated_at DESC, id DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                let summary = row_to_design_summary(r)?;
                let text_index: String = r.get(10)?;
                Ok((summary, text_index))
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for item in rows.flatten() {
            if q.is_empty()
                || item.0.title.to_ascii_lowercase().contains(&q)
                || item.1.to_ascii_lowercase().contains(&q)
            {
                out.push(item);
            }
        }
        Ok(out)
    }

    pub fn link_design_to_doc(&self, design_id: u64, doc_id: u64) -> Result<(), String> {
        let now = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO design_doc_refs (design_id, doc_id, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(design_id, doc_id) DO UPDATE SET updated_at = excluded.updated_at",
                params![design_id as i64, doc_id as i64, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn sync_doc_design_refs(&self, doc_id: u64, design_ids: &[u64]) -> Result<(), String> {
        let now = chrono::Utc::now().to_rfc3339();
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute("DELETE FROM design_doc_refs WHERE doc_id = ?1", params![doc_id as i64])
            .map_err(|e| e.to_string())?;
        for &design_id in design_ids {
            guard
                .execute(
                    "INSERT OR REPLACE INTO design_doc_refs (design_id, doc_id, updated_at) VALUES (?1, ?2, ?3)",
                    params![design_id as i64, doc_id as i64, now],
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn list_design_backlink_doc_ids(&self, design_id: u64) -> Result<Vec<u64>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        let mut stmt = guard
            .prepare("SELECT doc_id FROM design_doc_refs WHERE design_id = ?1 ORDER BY updated_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![design_id as i64], |r| Ok(r.get::<_, i64>(0)? as u64))
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn get_harness_config(&self, workspace_id: u64) -> Result<Option<StoredHarnessConfig>, String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .query_row(
                "SELECT workspace_id, base_url, model, api_key_enc, api_key_masked, temperature, system_prompt, updated_by, updated_at
                 FROM ai_harness_configs WHERE workspace_id = ?1",
                params![workspace_id as i64],
                |r| {
                    Ok(StoredHarnessConfig {
                        workspace_id: r.get::<_, i64>(0)? as u64,
                        base_url: r.get(1)?,
                        model: r.get(2)?,
                        api_key_enc: r.get(3)?,
                        api_key_masked: r.get(4)?,
                        temperature: r.get::<_, f64>(5)? as f32,
                        system_prompt: r.get(6)?,
                        updated_by: r.get::<_, i64>(7)? as u64,
                        updated_at: r.get(8)?,
                    })
                },
            )
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn save_harness_config(&self, cfg: &StoredHarnessConfig) -> Result<(), String> {
        let guard = self.conn.lock().map_err(|_| "db mutex poisoned".to_string())?;
        guard
            .execute(
                "INSERT INTO ai_harness_configs (workspace_id, base_url, model, api_key_enc, api_key_masked, temperature, system_prompt, updated_by, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(workspace_id) DO UPDATE SET
                    base_url = excluded.base_url,
                    model = excluded.model,
                    api_key_enc = excluded.api_key_enc,
                    api_key_masked = excluded.api_key_masked,
                    temperature = excluded.temperature,
                    system_prompt = excluded.system_prompt,
                    updated_by = excluded.updated_by,
                    updated_at = excluded.updated_at",
                params![
                    cfg.workspace_id as i64,
                    cfg.base_url,
                    cfg.model,
                    cfg.api_key_enc,
                    cfg.api_key_masked,
                    cfg.temperature as f64,
                    cfg.system_prompt,
                    cfg.updated_by as i64,
                    cfg.updated_at,
                ],
            )
            .map_err(|e| format!("save harness config: {e}"))?;
        Ok(())
    }
}

fn row_to_design_summary(r: &rusqlite::Row<'_>) -> rusqlite::Result<DesignSummary> {
    Ok(DesignSummary {
        id: r.get::<_, i64>(0)? as u64,
        workspace_id: r.get::<_, i64>(1)? as u64,
        owner_id: r.get::<_, i64>(2)? as u64,
        title: r.get(3)?,
        version: r.get::<_, i64>(4)? as u64,
        page_count: r.get::<_, i64>(5)?.max(0) as usize,
        node_count: r.get::<_, i64>(6)?.max(0) as usize,
        created_by: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
    })
}
