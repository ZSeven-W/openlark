//! Project actions. Proposed content is ephemeral until an explicit review.
//! Keep prompts, private provider settings, and credentials out of project data.
use crate::{project, WorkspaceSnapshot};
use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod drafts;
mod evidence;
mod inbox;
mod plan;
mod tasks;
mod templates;
mod transaction;
pub use drafts::*;
pub use evidence::*;
pub use inbox::*;
pub use plan::*;
pub use tasks::*;
pub use templates::*;
pub use transaction::*;

pub type Result<T> = std::result::Result<T, String>;
const KEY: &str = "automation";
const STALE: &str = "内容已变更，请重新预览 / Content changed. Refresh the preview.";
const ACCESS: &str = "此项目无法读取该条目 / Item unavailable in this project.";

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash, PartialOrd, Ord,
)]
pub struct Scope {
    pub workspace: u64,
    pub folder: Option<u64>,
}

impl Scope {
    pub fn root(workspace: u64) -> Self {
        Self {
            workspace,
            folder: None,
        }
    }
    pub fn valid(self, s: &WorkspaceSnapshot) -> bool {
        s.workspaces.iter().any(|w| w.id == self.workspace)
            && self.folder.is_none_or(|folder| {
                s.docs.iter().any(|d| {
                    d.id == folder
                        && d.workspace_id == self.workspace
                        && !d.trashed
                        && d.kind == "folder"
                })
            })
    }
    /// All live, accessible descendants. Orphaned and cyclic paths fail closed.
    pub fn contains(self, s: &WorkspaceSnapshot, id: u64) -> bool {
        let mut next = Some(id);
        let mut in_folder = self.folder.is_none();
        let mut seen = BTreeSet::new();
        while let Some(key) = next {
            if !seen.insert(key) {
                return false;
            }
            let Some(d) = s
                .docs
                .iter()
                .find(|d| d.id == key && d.workspace_id == self.workspace && !d.trashed)
            else {
                return false;
            };
            if Some(d.id) == self.folder && d.kind == "folder" {
                in_folder = true;
            }
            next = d.parent_id;
        }
        in_folder && s.workspaces.iter().any(|w| w.id == self.workspace)
    }

    pub fn label(self, s: &WorkspaceSnapshot) -> String {
        if let Some(id) = self.folder {
            project::path(s, id)
        } else {
            s.workspaces
                .iter()
                .find(|w| w.id == self.workspace)
                .map(|w| w.name.clone())
                .unwrap_or_default()
        }
    }
    pub fn key(self) -> String {
        format!("{}:{}", self.workspace, self.folder.unwrap_or_default())
    }
}

pub fn scopes(s: &WorkspaceSnapshot) -> Vec<Scope> {
    s.workspaces
        .iter()
        .flat_map(|w| {
            let root = Scope::root(w.id);
            std::iter::once(root).chain(
                s.docs
                    .iter()
                    .filter(move |d| d.kind == "folder" && root.contains(s, d.id))
                    .map(move |d| Scope {
                        folder: Some(d.id),
                        ..root
                    }),
            )
        })
        .collect()
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Ledger {
    pub tracks: BTreeMap<String, Tracking>,
    pub reports: BTreeMap<String, u64>,
    pub recurring: BTreeMap<String, Recurrence>,
    pub templates: Vec<Template>,
    pub deferred: BTreeMap<String, String>,
    pub dismissed: BTreeSet<String>,
}

impl Ledger {
    pub fn read(s: &WorkspaceSnapshot) -> Result<Self> {
        match s.projects.get(KEY) {
            None => Ok(Self::default()),
            Some(v) => serde_json::from_value(v.clone())
                .map_err(|_| "项目记录不可读 / Invalid project ledger".into()),
        }
    }
    fn save(&self, s: &mut WorkspaceSnapshot) -> Result<()> {
        let data =
            serde_json::to_value(self).map_err(|_| "项目记录保存失败 / Invalid project record")?;
        s.projects.insert(KEY.into(), data);
        Ok(())
    }
}

fn item(s: &mut WorkspaceSnapshot, scope: Scope, title: &str, kind: &str) -> u64 {
    let id = project::add_item(s, scope.folder, title, kind);
    if let Some(d) = s.docs.iter_mut().find(|d| d.id == id) {
        d.workspace_id = scope.workspace;
    }
    id
}

fn note(s: &mut WorkspaceSnapshot, scope: Scope, title: &str, markdown: &str) -> u64 {
    let id = project::add_note(s, scope.folder, title, markdown);
    if let Some(d) = s.docs.iter_mut().find(|d| d.id == id) {
        d.workspace_id = scope.workspace;
    }
    id
}

fn date(input: &str) -> Result<NaiveDate> {
    let parsed = NaiveDate::parse_from_str(input, "%Y-%m-%d")
        .map_err(|_| "请填写有效日期 YYYY-MM-DD / Invalid date")?;
    if parsed.to_string() != input {
        return Err("日期需为 YYYY-MM-DD / Use YYYY-MM-DD".into());
    }
    Ok(parsed)
}

pub fn date_add(input: &str, days: i64) -> Result<String> {
    let start = date(input)?;
    let delta = Days::new(days.unsigned_abs());
    let end = if days >= 0 {
        start.checked_add_days(delta)
    } else {
        start.checked_sub_days(delta)
    };
    end.map(|d| d.to_string())
        .ok_or_else(|| "日期超出范围 / Date out of range".into())
}

pub(crate) fn short(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[cfg(test)]
mod tests;
