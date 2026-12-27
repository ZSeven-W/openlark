//! Portable file exchange. Source bytes live in a preview, never in saved document history.
mod batch;
mod convert;
mod export;
mod files;
mod office;
mod portable;
mod versions;

use crate::model::*;
use base64::{engine::general_purpose::STANDARD, Engine};
pub use batch::{preview, ImportPlan, ImportRow, PreviewTask, Receipt};
pub use convert::{ColumnPreview, ImportOptions};
pub use export::{export_with_report, export_zip, ExportOptions, ExportReport};
pub use files::{
    resolve_path, resource, resource_uri, unpack_zip, SourceFile, MAX_ARCHIVE, MAX_FILE, MAX_FILES,
};
pub use office::presentation_bytes;
pub use portable::{merge, subset};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const KEY: &str = "formats";
const SNAPSHOT_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Catalog {
    items: BTreeMap<u64, Origin>,
    assets: BTreeMap<String, String>,
    blobs: BTreeMap<String, String>,
    latest: Option<Receipt>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Origin {
    digest: String,
    path: String,
    canvas: Option<String>,
    csv: Option<convert::Dialect>,
}

impl Catalog {
    fn read(s: &WorkspaceSnapshot) -> Result<Self, String> {
        match s.projects.get(KEY) {
            Some(v) => {
                serde_json::from_value(v.clone()).map_err(|_| "Invalid import catalog".into())
            }
            None => Ok(Self::default()),
        }
    }
    fn write(self, s: &mut WorkspaceSnapshot) -> Result<(), String> {
        s.projects.insert(
            KEY.into(),
            serde_json::to_value(self).map_err(|e| e.to_string())?,
        );
        Ok(())
    }
}

fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn ext(path: &str) -> String {
    path.rsplit('/')
        .next()
        .unwrap_or_default()
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

pub fn attachments(s: &WorkspaceSnapshot) -> Vec<String> {
    s.projects
        .get(KEY)
        .and_then(|v| v.get("assets"))
        .and_then(|v| v.as_object())
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

pub fn last_receipt(s: &WorkspaceSnapshot) -> Option<Receipt> {
    serde_json::from_value(s.projects.get(KEY)?.get("latest")?.clone()).ok()
}

/// Keep user-selected text columns lexical even after spreadsheet recalculation.
/// Also used when a linked report or slide reads a value from an imported table.
pub fn display_value<'a>(s: &WorkspaceSnapshot, doc_id: u64, cell: &'a SheetCell) -> &'a str {
    if !cell.raw.starts_with('=') {
        let text = s
            .projects
            .get(KEY)
            .and_then(|v| v.get("items"))
            .and_then(|items| items.get(doc_id.to_string()))
            .and_then(|v| v.get("csv"))
            .and_then(|v| v.get("textColumns"))
            .and_then(|v| v.as_array())
            .is_some_and(|cols| cols.iter().any(|c| c.as_u64() == Some(cell.col as u64)));
        if text || cell.computed.is_empty() {
            return &cell.raw;
        }
    }
    &cell.computed
}

#[cfg(test)]
mod tests;
