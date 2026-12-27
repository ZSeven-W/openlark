//! Restore previews never go into the shared snapshot. The review, transfer,
//! and commit steps all bind to the same workspace and verified source bytes.
mod panel;
use crate::app_view::OpenLarkAppView as View;
use jian_ui::prelude::*;
use openlark_core::{
    continuity::{self as domain, Inspection, Plan, RestoreMode},
    WorkspaceSnapshot,
};
pub use panel::render;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct State {
    catalog: Value,
    files: Vec<Value>,
    pin: Option<u64>,
    include_unlinked: bool,
    inspection: Option<Inspection>,
    root: Option<u64>,
    preview: Option<Plan>,
    mode: RestoreMode,
    page: usize,
    pin_page: usize,
    archive_page: usize,
    file_page: usize,
    receipts: BTreeMap<usize, String>,
    target: String,
    paused: bool,
    transferring: bool,
    applied: Option<String>,
    pub conflicts: Vec<domain::Conflict>,
    conflict_page: usize,
    tab: u8,
}

pub fn record_conflicts(v: &mut View, base: &WorkspaceSnapshot, remote: &WorkspaceSnapshot) {
    let rows = domain::compare(base, &v.snapshot, remote);
    if !rows.is_empty() {
        v.workbench.continuity.conflicts = rows;
        v.workbench.continuity.conflict_page = 0;
    }
}

fn ask(v: &mut View, op: &str, data: Value) {
    if v.workbench.request("continuity", op, data) {
        v.workbench.status.clear()
    }
}

fn preview(v: &mut View, mode: RestoreMode) -> Result<(), String> {
    let state = &mut v.workbench.continuity;
    if state.transferring || v.workbench.busy {
        return Err("Finish the current transfer first".into());
    }
    state.preview = None;
    state.applied = None;
    let review = state.inspection.as_ref().ok_or("Open an archive first")?;
    let plan = domain::preview_in(&v.snapshot, review, state.root, mode, v.active_workspace_id)?;
    state.target = domain::signature(&v.snapshot);
    state.mode = mode;
    state.preview = Some(plan);
    state.receipts.clear();
    state.paused = true;
    v.workbench.status.clear();
    Ok(())
}

fn next(v: &mut View, cx: &mut Context<View>) -> Result<(), String> {
    let state = &mut v.workbench.continuity;
    let archive = state.inspection.as_ref().ok_or("Archive closed")?;
    let plan = state
        .preview
        .as_ref()
        .ok_or("Please review before restoring")?;
    if state.paused || !v.workbench.open || v.workbench.section != "continuity" {
        state.paused = true;
        return Ok(());
    }
    if state
        .preview
        .as_ref()
        .is_none_or(|p| p.destination != v.active_workspace_id)
        || state.target != domain::signature(&v.snapshot)
    {
        return Err("Workspace changed, check the preview again".into());
    }
    if let Some(index) = plan.files.iter().find(|i| !state.receipts.contains_key(i)) {
        let data = json!({"fingerprint":archive.fingerprint,"index":index,"receipts":state.receipts,
            "revision":archive.revision,"empty":state.mode==RestoreMode::Migrate});
        state.transferring = true;
        ask(v, "transfer", data);
        return Ok(());
    }
    // Verify server revision and all receipts again before exposing any imported documents.
    let data = json!({"fingerprint":archive.fingerprint,"receipts":state.receipts,
        "revision":archive.revision,"empty":state.mode==RestoreMode::Migrate});
    state.transferring = true;
    ask(v, "validate", data);
    cx.notify();
    Ok(())
}

fn receive(v: &mut View, op: &str, data: Value, cx: &mut Context<View>) -> Result<(), String> {
    let state = &mut v.workbench.continuity;
    let locale = v.admin_extras.locale;
    state.transferring = false;
    match op {
        "close" => {}
        "list" | "backup" | "pin" | "schedule" | "stop" => {
            state.catalog = data;
            state.archive_page = 0;
            if op != "list" {
                state.tab = 1;
                v.workbench.status = locale
                    .text(
                        "操作成功，请保管好恢复密钥。",
                        "Done. Store the recovery key separately.",
                    )
                    .to_string();
            }
        }
        "files" => state.files = data.as_array().cloned().ok_or("Invalid attachment list")?,
        "open" | "load" => {
            let inspected = serde_json::from_value::<Inspection>(data)
                .map_err(|_| "Archive cannot be read by this version")?;
            domain::validate(&inspected.snapshot)?;
            domain::file_bytes(&inspected.files)?;
            state.inspection = Some(inspected);
            state.page = 0;
            state.file_page = 0;
            state.preview = None;
            state.receipts.clear();
            state.root = None;
            state.tab = 2;
            state.mode = RestoreMode::Copy;
            state.applied = None;
        }
        "transfer" => {
            let i = data["index"].as_u64().ok_or("Invalid receipt")? as usize;
            let id = data["id"]
                .as_str()
                .ok_or("Invalid file identifier")?
                .to_owned();
            if state.receipts.values().any(|other| other == &id) {
                return Err("Duplicate transfer receipt".into());
            }
            state.receipts.insert(i, id);
            next(v, cx)?;
        }
        "validate" => {
            if state.paused || !v.workbench.open || v.workbench.section != "continuity" {
                state.paused = true;
                return Ok(());
            }
            if state
                .preview
                .as_ref()
                .is_none_or(|p| p.destination != v.active_workspace_id)
                || state.target != domain::signature(&v.snapshot)
            {
                return Err("Target changed before restore".into());
            }
            let archive = state.inspection.as_ref().ok_or("Archive closed")?;
            if data["fingerprint"].as_str() != Some(&archive.fingerprint) {
                return Err("Reopen the verified archive".into());
            }
            let out = domain::apply_in(
                &v.snapshot,
                archive,
                state.root,
                state.mode,
                &state.receipts,
                v.active_workspace_id,
            )?;
            state.applied = Some(domain::signature(&out));
            state.preview = None;
            state.paused = true;
            v.snapshot = out;
            v.project_changed(cx);
            v.workbench.status = locale
                .text(
                    "已恢复到工作区。同步完成后点击「核对云端」。",
                    "Restored. Verify cloud data once sync completes.",
                )
                .into();
        }
        "verify" => {
            let remote: WorkspaceSnapshot =
                serde_json::from_value(data).map_err(|_| "Wait for sync and try again")?;
            if state.applied.as_deref() != Some(&domain::signature(&remote)) {
                return Err(locale
                    .text(
                        "已保存版本与本次恢复不一致。请检查同步状态。",
                        "Saved revision differs from this restore. Check sync status.",
                    )
                    .into());
            }
            v.workbench.status = locale
                .text(
                    "工作区和附件均已核对。",
                    "Workspace and attachments verified.",
                )
                .into();
        }
        "extract" | "key" | "archive" | "drill" => {
            v.workbench.status = if op == "drill" {
                locale.text(
                    "空目录恢复演练通过，临时数据已清理。",
                    "Empty-directory recovery verified. Test data removed.",
                )
            } else {
                locale.text("已保存，请安全保管。", "Saved. Keep the file secure.")
            }
            .into();
        }
        _ => return Err("Unsupported recovery action".into()),
    }
    Ok(())
}
fn notice(v: &mut View, result: Result<(), String>) {
    if let Err(e) = result {
        let state = &mut v.workbench.continuity;
        state.transferring = false;
        state.paused = true;
        v.workbench.status = e;
    }
}

pub fn finish(v: &mut View, op: &str, result: Result<Value, String>, cx: &mut Context<View>) {
    let result = result.and_then(|data| receive(v, op, data, cx));
    notice(v, result);
    cx.notify()
}
