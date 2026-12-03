//! Background job scheduler & admin manual trigger endpoints:
//! - Periodic automatic document/sheet/base version snapshots (skipping unchanged content hash)
//! - Data retention policy sweeper (purges expired trash, sessions/reset tokens, old audit logs)
//! - Base scheduled automation runner (evaluates time-triggered automation rules & logs executions)
//! - Periodic CollabHub `compact_at_barrier` tombstone GC sweep

use std::collections::HashMap;
use std::time::Duration;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{Duration as ChronoDuration, Utc};
use openlark_core::model::BaseTable;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::collab_hub::markdown_to_doc_and_ops;
use crate::routes::{client_ip_public, record_audit_public, require_auth_public};
use crate::security::sha256_hex;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobSchedulerConfig {
    pub snapshot_interval_secs: u64,
    pub retention_interval_secs: u64,
    pub automation_interval_secs: u64,
    pub compact_interval_secs: u64,
    pub retention_trash_days: i64,
    pub retention_audit_days: i64,
}

impl JobSchedulerConfig {
    pub fn from_env() -> Self {
        let parse_u64 = |k: &str, default: u64| -> u64 {
            std::env::var(k)
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|&v| v > 0)
                .unwrap_or(default)
        };
        let parse_i64 = |k: &str, default: i64| -> i64 {
            std::env::var(k)
                .ok()
                .and_then(|v| v.parse::<i64>().ok())
                .filter(|&v| v >= 0)
                .unwrap_or(default)
        };
        Self {
            snapshot_interval_secs: parse_u64("OPENLARK_JOB_SNAPSHOT_INTERVAL_SECS", 300),
            retention_interval_secs: parse_u64("OPENLARK_JOB_RETENTION_INTERVAL_SECS", 3600),
            automation_interval_secs: parse_u64("OPENLARK_JOB_AUTOMATION_INTERVAL_SECS", 60),
            compact_interval_secs: parse_u64("OPENLARK_JOB_COMPACT_INTERVAL_SECS", 120),
            retention_trash_days: parse_i64("OPENLARK_RETENTION_TRASH_DAYS", 30),
            retention_audit_days: parse_i64("OPENLARK_RETENTION_AUDIT_DAYS", 90),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetentionPolicyConfig {
    pub trash_retention_days: i64,
    pub audit_log_retention_days: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRunReport {
    pub id: u64,
    pub job_name: String,
    pub status: String,
    pub items_processed: u64,
    pub details: Value,
    pub started_at: String,
    pub finished_at: String,
}

fn load_retention_policy(state: &AppState) -> RetentionPolicyConfig {
    if let Ok(Some(raw)) = state.db.get_iam_config("retention") {
        if let Ok(cfg) = serde_json::from_str::<RetentionPolicyConfig>(&raw) {
            return cfg;
        }
    }
    RetentionPolicyConfig {
        trash_retention_days: state.job_config.retention_trash_days,
        audit_log_retention_days: state.job_config.retention_audit_days,
    }
}

fn record_job_run(
    state: &AppState,
    job_name: &str,
    status: &str,
    items_processed: u64,
    details: Value,
    started_at: String,
) -> JobRunReport {
    let finished_at = Utc::now().to_rfc3339();
    let id = state.db.alloc_id().unwrap_or(1);
    let details_json = serde_json::to_string(&details).unwrap_or_else(|_| "{}".into());
    let _ = state.db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO job_runs (id, job_name, status, items_processed, details_json, started_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id as i64,
                job_name,
                status,
                items_processed as i64,
                details_json,
                started_at,
                finished_at
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    });
    JobRunReport {
        id,
        job_name: job_name.to_string(),
        status: status.to_string(),
        items_processed,
        details,
        started_at,
        finished_at,
    }
}

/// Spawns periodic tokio background tasks for auto-snapshots, retention sweeping,
/// scheduled base automations, and CollabHub tombstone GC.
pub fn spawn_background_jobs(state: AppState) {
    let cfg = state.job_config.clone();

    // 1. Periodic Auto Version Snapshots
    {
        let st = state.clone();
        let interval_secs = cfg.snapshot_interval_secs.max(5);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
            ticker.tick().await; // skip immediate tick at boot
            loop {
                ticker.tick().await;
                let _ = run_auto_snapshots(&st).await;
            }
        });
    }

    // 2. Periodic Data Retention Policy Sweeper
    {
        let st = state.clone();
        let interval_secs = cfg.retention_interval_secs.max(10);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let _ = run_retention_sweeper(&st).await;
            }
        });
    }

    // 3. Periodic Base Scheduled Automation Runner
    {
        let st = state.clone();
        let interval_secs = cfg.automation_interval_secs.max(5);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let _ = run_base_automations(&st).await;
            }
        });
    }

    // 4. Periodic CollabHub `compact_at_barrier` Maintenance Tick
    {
        let st = state.clone();
        let interval_secs = cfg.compact_interval_secs.max(5);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let _ = run_collab_gc(&st, false).await;
            }
        });
    }
}

// ===========================================================================
// Job 1: Automatic Document / Sheet / Base Version Snapshots
// ===========================================================================

pub async fn run_auto_snapshots(state: &AppState) -> JobRunReport {
    let started_at = Utc::now().to_rfc3339();
    let mut docs_snapshotted = 0u64;
    let mut docs_skipped = 0u64;
    let mut sheets_snapshotted = 0u64;
    let mut sheets_skipped = 0u64;
    let mut bases_snapshotted = 0u64;
    let mut bases_skipped = 0u64;

    // 1. Docs
    let docs_to_check: Vec<(u64, String, String, u64)> = {
        let g = state.inner.read().await;
        g.snapshot
            .docs
            .iter()
            .filter(|d| !d.trashed && d.kind == "doc")
            .filter_map(|d| {
                g.snapshot
                    .doc_contents
                    .iter()
                    .find(|c| c.doc_id == d.id)
                    .map(|c| (d.id, d.title.clone(), c.markdown.clone(), c.revision))
            })
            .collect()
    };

    for (doc_id, title, markdown, rev) in docs_to_check {
        let hash = sha256_hex(markdown.as_bytes());
        let meta_key = format!("auto_snap_hash:doc:{doc_id}");
        if state.db.get_meta(&meta_key).ok().flatten().as_deref() == Some(hash.as_str()) {
            docs_skipped += 1;
            continue;
        }
        let (head_seq, _) = state.db.get_doc_head(doc_id).unwrap_or((rev, 1));
        let seq = head_seq.max(rev);
        let snap_bytes = markdown_to_doc_and_ops(&markdown, 1)
            .ok()
            .and_then(|(mut d, _)| d.encode_state().ok());
        let label = format!("Auto Snapshot {}", Utc::now().format("%Y-%m-%d %H:%M"));
        if state
            .db
            .create_doc_version(
                doc_id,
                seq,
                &title,
                &label,
                "system-scheduler",
                "auto",
                &markdown,
                snap_bytes.as_deref(),
            )
            .is_ok()
        {
            let _ = state.db.set_meta(&meta_key, &hash);
            docs_snapshotted += 1;
        }
    }

    // 2. Sheets
    let sheets_rows: Vec<(u64, String, i64, String, String)> = state
        .db
        .with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT doc_id, title, revision, data_json, versions_json FROM sheets")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)? as u64,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    for (doc_id, title, rev, data_json, versions_json) in sheets_rows {
        let hash = sha256_hex(data_json.as_bytes());
        let meta_key = format!("auto_snap_hash:sheet:{doc_id}");
        if state.db.get_meta(&meta_key).ok().flatten().as_deref() == Some(hash.as_str()) {
            sheets_skipped += 1;
            continue;
        }
        let mut versions: Vec<Value> = serde_json::from_str(&versions_json).unwrap_or_default();
        let vid = state.db.alloc_id().unwrap_or(1);
        versions.push(json!({
            "id": vid,
            "label": format!("Auto Sheet Snapshot r{rev}"),
            "title": title,
            "revision": rev,
            "kind": "auto",
            "author": "system-scheduler",
            "contentHash": hash,
            "createdAt": Utc::now().to_rfc3339(),
        }));
        if versions.len() > 50 {
            let excess = versions.len() - 50;
            versions.drain(..excess);
        }
        let new_vjson = serde_json::to_string(&versions).unwrap_or_else(|_| "[]".into());
        let saved = state.db.with_conn(|conn| {
            conn.execute(
                "UPDATE sheets SET versions_json = ?1 WHERE doc_id = ?2",
                params![new_vjson, doc_id as i64],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        });
        if saved.is_ok() {
            let _ = state.db.set_meta(&meta_key, &hash);
            sheets_snapshotted += 1;
        }
    }

    // 3. Bases
    let bases_rows: Vec<(u64, String, i64, String)> = state
        .db
        .with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT doc_id, name, revision, data_json FROM bases")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)? as u64,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    for (doc_id, name, rev, data_json) in bases_rows {
        let hash = sha256_hex(data_json.as_bytes());
        let meta_key = format!("auto_snap_hash:base:{doc_id}");
        if state.db.get_meta(&meta_key).ok().flatten().as_deref() == Some(hash.as_str()) {
            bases_skipped += 1;
            continue;
        }
        let snap_list_key = format!("base_auto_snapshots:{doc_id}");
        let mut list: Vec<Value> = state
            .db
            .get_meta(&snap_list_key)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        list.push(json!({
            "id": state.db.alloc_id().unwrap_or(1),
            "name": name,
            "revision": rev,
            "contentHash": hash,
            "createdAt": Utc::now().to_rfc3339(),
        }));
        if list.len() > 50 {
            let excess = list.len() - 50;
            list.drain(..excess);
        }
        if let Ok(encoded) = serde_json::to_string(&list) {
            let _ = state.db.set_meta(&snap_list_key, &encoded);
            let _ = state.db.set_meta(&meta_key, &hash);
            bases_snapshotted += 1;
        }
    }

    let total_created = docs_snapshotted + sheets_snapshotted + bases_snapshotted;
    record_job_run(
        state,
        "auto_snapshots",
        "completed",
        total_created,
        json!({
            "docsSnapshotted": docs_snapshotted,
            "docsSkippedUnchanged": docs_skipped,
            "sheetsSnapshotted": sheets_snapshotted,
            "sheetsSkippedUnchanged": sheets_skipped,
            "basesSnapshotted": bases_snapshotted,
            "basesSkippedUnchanged": bases_skipped,
        }),
        started_at,
    )
}

// ===========================================================================
// Job 2: Data Retention Policy Sweeper
// ===========================================================================

pub async fn run_retention_sweeper(state: &AppState) -> JobRunReport {
    let started_at = Utc::now().to_rfc3339();
    let policy = load_retention_policy(state);

    let trash_cutoff = (Utc::now() - ChronoDuration::days(policy.trash_retention_days.max(0))).to_rfc3339();
    let audit_cutoff =
        (Utc::now() - ChronoDuration::days(policy.audit_log_retention_days.max(0))).to_rfc3339();

    let expired_sessions = state.db.purge_expired_sessions().unwrap_or(0) as u64;
    let expired_tokens = state.db.purge_expired_tokens_and_challenges().unwrap_or(0) as u64;
    let purged_audit_logs = state.db.purge_old_audit_logs(&audit_cutoff).unwrap_or(0) as u64;
    let purged_doc_ids = state
        .db
        .purge_expired_trashed_docs(&trash_cutoff)
        .unwrap_or_default();

    if !purged_doc_ids.is_empty() {
        let mut g = state.inner.write().await;
        g.snapshot.docs.retain(|d| !purged_doc_ids.contains(&d.id));
        g.snapshot
            .doc_contents
            .retain(|c| !purged_doc_ids.contains(&c.doc_id));
        g.snapshot
            .sheets
            .retain(|s| !purged_doc_ids.contains(&s.doc_id));
        g.snapshot
            .bases
            .retain(|b| !purged_doc_ids.contains(&b.doc_id));
        g.snapshot
            .slides
            .retain(|s| !purged_doc_ids.contains(&s.doc_id));
        g.snapshot
            .boards
            .retain(|b| !purged_doc_ids.contains(&b.doc_id));
    }

    let purged_trash = purged_doc_ids.len() as u64;
    let total = expired_sessions + expired_tokens + purged_audit_logs + purged_trash;

    record_job_run(
        state,
        "retention_sweeper",
        "completed",
        total,
        json!({
            "trashRetentionDays": policy.trash_retention_days,
            "auditLogRetentionDays": policy.audit_log_retention_days,
            "expiredSessionsPurged": expired_sessions,
            "expiredTokensPurged": expired_tokens,
            "purgedTrashDocs": purged_trash,
            "purgedTrashDocIds": purged_doc_ids,
            "purgedAuditLogs": purged_audit_logs,
        }),
        started_at,
    )
}

// ===========================================================================
// Job 3: Base Scheduled Automation Runner
// ===========================================================================

pub async fn run_base_automations(state: &AppState) -> JobRunReport {
    let started_at = Utc::now().to_rfc3339();
    let bases: Vec<(u64, String, String, String)> = state
        .db
        .with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT doc_id, name, data_json, automations_json FROM bases")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)? as u64,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let mut rules_evaluated = 0u64;
    let mut rules_executed = 0u64;
    let mut execution_summaries = Vec::new();

    for (base_id, base_name, data_json, automations_json) in bases {
        let rules: Vec<Value> = serde_json::from_str(&automations_json).unwrap_or_default();
        if rules.is_empty() {
            continue;
        }
        let table: Option<BaseTable> = serde_json::from_str(&data_json).ok();
        let records = table.as_ref().map(|t| t.records.as_slice()).unwrap_or(&[]);

        for rule in rules {
            rules_evaluated += 1;
            let enabled = rule.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            if !enabled {
                continue;
            }
            let trigger = rule
                .get("trigger")
                .or_else(|| rule.get("triggerType"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let trigger_lower = trigger.to_ascii_lowercase();
            let is_scheduled = trigger_lower.contains("schedule")
                || trigger_lower.contains("cron")
                || trigger_lower.contains("time")
                || trigger_lower.contains("interval")
                || trigger_lower.contains("daily");
            if !is_scheduled {
                continue;
            }

            let rule_id = rule
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| rule.get("id").and_then(Value::as_u64).map(|n| n.to_string()))
                .unwrap_or_else(|| format!("rule_{rules_evaluated}"));
            let rule_name = rule
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Scheduled Rule")
                .to_string();
            let filter_status = rule
                .get("filterStatus")
                .and_then(Value::as_str)
                .map(|s| s.to_ascii_lowercase());

            let matched_count = if let Some(ref fs) = filter_status {
                records
                    .iter()
                    .filter(|r| format!("{:?}", r.status).to_ascii_lowercase() == *fs)
                    .count() as u64
            } else {
                records.len() as u64
            };

            let action = rule
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("notify");
            let detail = format!(
                "Evaluated scheduled rule '{rule_name}' on base '{base_name}' (trigger={trigger}, action={action}, matched={matched_count})"
            );

            if action.eq_ignore_ascii_case("notify") {
                let nid = state.db.alloc_id().unwrap_or(1);
                let now_str = Utc::now().to_rfc3339();
                let _ = state.db.with_conn(|conn| {
                    conn.execute(
                        "INSERT INTO notifications (id, user_id, title, body, read, created_at) VALUES (?1, 1, ?2, ?3, 0, ?4)",
                        params![nid as i64, format!("[Automation] {rule_name}"), detail, now_str],
                    )
                    .map_err(|e| e.to_string())?;
                    Ok(())
                });
            }

            let log_id = state.db.alloc_id().unwrap_or(1);
            let executed_at = Utc::now().to_rfc3339();
            let _ = state.db.with_conn(|conn| {
                conn.execute(
                    "INSERT INTO base_automation_logs (id, base_id, rule_id, rule_name, trigger_type, status, matched_records, detail, executed_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 'executed', ?6, ?7, ?8)",
                    params![
                        log_id as i64,
                        base_id as i64,
                        rule_id,
                        rule_name,
                        trigger,
                        matched_count as i64,
                        detail,
                        executed_at
                    ],
                )
                .map_err(|e| e.to_string())?;
                Ok(())
            });

            rules_executed += 1;
            execution_summaries.push(json!({
                "logId": log_id,
                "baseId": base_id,
                "ruleId": rule_id,
                "ruleName": rule_name,
                "matchedRecords": matched_count,
                "action": action,
            }));
        }
    }

    record_job_run(
        state,
        "base_automations",
        "completed",
        rules_executed,
        json!({
            "rulesEvaluated": rules_evaluated,
            "rulesExecuted": rules_executed,
            "executions": execution_summaries,
        }),
        started_at,
    )
}

// ===========================================================================
// Job 4: CollabHub `compact_at_barrier` Tombstone GC Sweep
// ===========================================================================

pub async fn run_collab_gc(state: &AppState, force: bool) -> JobRunReport {
    let started_at = Utc::now().to_rfc3339();
    let (rooms_compacted, total_pruned) = state.collab_hub.compact_all_rooms(&state.db, force).await;
    record_job_run(
        state,
        "collab_gc",
        "completed",
        total_pruned as u64,
        json!({
            "force": force,
            "roomsCompacted": rooms_compacted,
            "tombstonesPruned": total_pruned,
            "threshold": state.collab_hub.gc_tombstone_threshold(),
        }),
        started_at,
    )
}

// ===========================================================================
// Admin HTTP Routes for Jobs, Retention, Automations & Collab GC
// ===========================================================================

pub async fn get_jobs_status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let recent_runs: Vec<JobRunReport> = state
        .db
        .with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, job_name, status, items_processed, details_json, started_at, finished_at
                     FROM job_runs ORDER BY id DESC LIMIT 50",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    let dj: String = r.get(4)?;
                    Ok(JobRunReport {
                        id: r.get::<_, i64>(0)? as u64,
                        job_name: r.get(1)?,
                        status: r.get(2)?,
                        items_processed: r.get::<_, i64>(3)? as u64,
                        details: serde_json::from_str(&dj).unwrap_or(json!({})),
                        started_at: r.get(5)?,
                        finished_at: r.get(6)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let mut last_by_job: HashMap<String, JobRunReport> = HashMap::new();
    for run in &recent_runs {
        last_by_job
            .entry(run.job_name.clone())
            .or_insert_with(|| run.clone());
    }

    let automation_logs_count: i64 = state
        .db
        .with_conn(|conn| {
            conn.query_row("SELECT COUNT(*) FROM base_automation_logs", [], |r| r.get(0))
                .map_err(|e| e.to_string())
        })
        .unwrap_or(0);

    Json(json!({
        "ok": true,
        "config": state.job_config,
        "retentionPolicy": load_retention_policy(&state),
        "availableJobs": ["auto_snapshots", "retention_sweeper", "base_automations", "collab_gc"],
        "lastRuns": last_by_job,
        "recentRuns": recent_runs,
        "automationLogsCount": automation_logs_count,
    }))
    .into_response()
}

pub async fn trigger_job(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(job): AxumPath<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let force = query
        .get("force")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

    let report = match job.to_ascii_lowercase().as_str() {
        "auto_snapshots" | "snapshots" | "snapshot" => run_auto_snapshots(&state).await,
        "retention_sweeper" | "retention" | "sweep" => run_retention_sweeper(&state).await,
        "base_automations" | "automations" | "automation" => run_base_automations(&state).await,
        "collab_gc" | "gc" | "tombstone_gc" => run_collab_gc(&state, force).await,
        _ => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({
                    "error": format!("unknown job '{job}'"),
                    "availableJobs": ["auto_snapshots", "retention_sweeper", "base_automations", "collab_gc"]
                })),
            )
                .into_response();
        }
    };

    record_audit_public(
        &state,
        1,
        &ctx.user,
        "admin.job.triggered",
        "job",
        &report.job_name,
        &format!("items_processed={}", report.items_processed),
        &client_ip_public(&headers),
    )
    .await;

    Json(report).into_response()
}

pub async fn get_retention_config(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    Json(load_retention_policy(&state)).into_response()
}

pub async fn put_retention_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(cfg): Json<RetentionPolicyConfig>,
) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "PUT").await {
        return r;
    }
    if let Ok(s) = serde_json::to_string(&cfg) {
        let _ = state.db.set_iam_config("retention", &s);
    }
    Json(cfg).into_response()
}

pub async fn list_automation_logs(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let logs: Vec<Value> = state
        .db
        .with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, base_id, rule_id, rule_name, trigger_type, status, matched_records, detail, executed_at
                     FROM base_automation_logs ORDER BY id DESC LIMIT 100",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(json!({
                        "id": r.get::<_, i64>(0)?,
                        "baseId": r.get::<_, i64>(1)?,
                        "ruleId": r.get::<_, String>(2)?,
                        "ruleName": r.get::<_, String>(3)?,
                        "triggerType": r.get::<_, String>(4)?,
                        "status": r.get::<_, String>(5)?,
                        "matchedRecords": r.get::<_, i64>(6)?,
                        "detail": r.get::<_, String>(7)?,
                        "executedAt": r.get::<_, String>(8)?,
                    }))
                })
                .map_err(|e| e.to_string())?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();
    Json(json!({ "logs": logs })).into_response()
}

pub async fn get_collab_gc_stats(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let hub = state.collab_hub.hub_metrics_snapshot().await;
    let rooms = state.collab_hub.all_doc_room_gc_stats().await;
    Json(json!({
        "threshold": state.collab_hub.gc_tombstone_threshold(),
        "totalCompactions": hub.total_compactions,
        "totalTombstonesPruned": hub.total_tombstones_pruned,
        "rooms": rooms,
    }))
    .into_response()
}
