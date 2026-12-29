//! The delivery contract is intentionally separate from editable documents.
//! Only projected, explicitly selected values can cross a guest boundary.
use crate::WorkspaceSnapshot;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod projection;
pub use projection::candidates;
#[cfg(test)]
mod tests;

pub const MAX_RELEASE: usize = 192 * 1024;
pub const HISTORY: usize = 5;
pub const MAX_FEEDBACK: usize = 128;

/// A field is a complete, individually reviewed display unit. Its human
/// locator is independent from the source document's private identifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub label: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[i32; 4]>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub doc: u64,
    pub title: String,
    pub kind: String,
    pub fields: Vec<Field>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    pub id: String,
    pub name: String,
    pub size: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    pub title: String,
    pub note: String,
    pub materials: Vec<Material>,
    pub files: Vec<File>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edition {
    pub version: u32,
    pub published: u64,
    pub content: Publication,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Comment,
    Approve,
    Return,
}
impl Decision {
    pub fn label(self) -> &'static str {
        match self {
            Self::Comment => "💬",
            Self::Approve => "✓",
            Self::Return => "↩",
        }
    }
}
/// Indexed into a frozen edition, never into a live editor view.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub page: usize,
    pub field: usize,
    #[serde(default)]
    pub point: Option<[u8; 2]>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Feedback {
    pub id: String,
    pub version: u32,
    pub anchor: Anchor,
    pub decision: Decision,
    pub text: String,
    pub created: u64,
    pub resolved: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub client: String,
    pub editions: Vec<Edition>,
    pub feedback: Vec<Feedback>,
    /// A new publication can narrow, but never resurrect, hidden versions.
    pub public_from: u32,
    pub downloads: bool,
    pub revoked: Option<u64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Listing {
    pub id: String,
    pub title: String,
    pub client: String,
    pub version: u32,
    pub expires: u64,
    pub revoked: Option<u64>,
    pub downloads: bool,
    pub pending: usize,
    pub visits: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    Invalid,
    Changed,
    Missing,
    Denied,
    Full,
}
fn valid_label(value: &str, limit: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= limit
        && !value.chars().any(char::is_control)
}

impl Publication {
    /// Compare the exact reviewed projection with the saved workspace. A
    /// stale field cannot silently turn into a different cell or paragraph.
    pub fn validate(&self, s: &WorkspaceSnapshot, files: &[File]) -> Result<(), Fault> {
        if !valid_label(&self.title, 120)
            || (!self.note.is_empty() && !valid_label(&self.note, 500))
            || !(1..=40).contains(&self.materials.len())
            || self.files.len() > 20
        {
            return Err(Fault::Invalid);
        }
        if serde_json::to_vec(self).map_err(|_| Fault::Invalid)?.len() > MAX_RELEASE {
            return Err(Fault::Full);
        }
        let mut seen = BTreeSet::new();
        let mut project = None;
        for item in &self.materials {
            if !seen.insert(item.doc) || item.fields.is_empty() {
                return Err(Fault::Invalid);
            }
            let meta = s
                .docs
                .iter()
                .find(|d| d.id == item.doc && !d.trashed)
                .ok_or(Fault::Missing)?;
            if *project.get_or_insert(meta.workspace_id) != meta.workspace_id {
                return Err(Fault::Denied);
            }
            if !crate::hub::studio::can_share(s, meta.workspace_id, item.doc) {
                return Err(Fault::Denied);
            }
            let live = candidates(s, item.doc).ok_or(Fault::Missing)?;
            if item.title != live.title || item.kind != live.kind {
                return Err(Fault::Changed);
            }
            let mut fields = live.fields.iter();
            // Order and uniqueness are part of the reviewed payload.
            for f in &item.fields {
                if !fields.any(|row| row == f) {
                    return Err(Fault::Changed);
                }
            }
        }
        let mut attachments = BTreeSet::new();
        for f in &self.files {
            if !attachments.insert(&f.id) || !files.contains(f) {
                return Err(Fault::Missing);
            }
        }
        Ok(())
    }
    pub fn target(&self, anchor: &Anchor) -> Option<(&Material, &Field)> {
        let item = self.materials.get(anchor.page)?;
        let f = item.fields.get(anchor.field)?;
        if let Some([x, y]) = anchor.point {
            if x > 100
                || y > 100
                || !(item.kind == "slides" || item.kind == "board" || f.bounds.is_some())
            {
                return None;
            }
        }
        Some((item, f))
    }
}

impl Record {
    pub fn new(client: String) -> Result<Self, Fault> {
        if !valid_label(&client, 100) {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            client,
            editions: vec![],
            feedback: vec![],
            public_from: 1,
            downloads: false,
            revoked: None,
        })
    }
    pub fn version(&self) -> u32 {
        self.editions.last().map_or(0, |e| e.version)
    }
    pub fn publish(
        &mut self,
        expected: u32,
        content: Publication,
        now: u64,
        keep_history: bool,
        downloads: bool,
    ) -> Result<(), Fault> {
        if self.revoked.is_some() {
            return Err(Fault::Denied);
        }
        if self.version() != expected {
            return Err(Fault::Changed);
        }
        let version = expected.checked_add(1).ok_or(Fault::Full)?;
        if !downloads && !content.files.is_empty() {
            return Err(Fault::Denied);
        }
        if self.editions.len() >= HISTORY {
            let first = self.editions[0].version;
            // Do not drop the material a pending review points to.
            if self
                .feedback
                .iter()
                .any(|f| f.version == first && !f.resolved)
            {
                return Err(Fault::Changed);
            }
            self.editions.remove(0);
            self.feedback.retain(|f| f.version != first);
        }
        self.downloads = downloads;
        if !keep_history {
            self.public_from = version
        }
        self.editions.push(Edition {
            version,
            published: now,
            content,
        });
        Ok(())
    }
    pub fn revoke(&mut self, now: u64) {
        self.revoked.get_or_insert(now);
    }
    pub fn edition(&self, version: u32) -> Option<&Edition> {
        self.editions.iter().find(|e| e.version == version)
    }
    pub fn public(&self, version: u32) -> Result<&Edition, Fault> {
        if self.revoked.is_some() || version < self.public_from {
            return Err(Fault::Missing);
        }
        self.edition(version).ok_or(Fault::Missing)
    }
    pub fn file(&self, version: u32, index: usize) -> Result<&File, Fault> {
        let ed = self.public(version)?;
        if !self.downloads {
            return Err(Fault::Denied);
        }
        ed.content.files.get(index).ok_or(Fault::Missing)
    }
    pub fn add_feedback(&mut self, feedback: Feedback) -> Result<(), Fault> {
        if self
            .public(feedback.version)?
            .content
            .target(&feedback.anchor)
            .is_none()
            || (!feedback.text.is_empty() && !valid_label(&feedback.text, 1000))
            || (feedback.decision != Decision::Approve && feedback.text.trim().is_empty())
        {
            return Err(Fault::Invalid);
        }
        if self.feedback.len() >= MAX_FEEDBACK {
            if let Some(i) = self.feedback.iter().position(|f| f.resolved) {
                self.feedback.remove(i);
            } else {
                return Err(Fault::Full);
            }
        }
        self.feedback.push(feedback);
        Ok(())
    }
    /// This allow-list is the only public serialization path. Never return
    /// source ids, file UUIDs, account records, internal tasks or hidden history.
    pub fn guest(&self, version: u32) -> Result<serde_json::Value, Fault> {
        use serde_json::json;
        let e = self.public(version)?;
        let materials: Vec<_> = e
            .content
            .materials
            .iter()
            .map(|m| {
                json!({
                    "title":m.title,"kind":m.kind,"fields":m.fields
                })
            })
            .collect();
        let files: Vec<_> = e
            .content
            .files
            .iter()
            .filter(|_| self.downloads)
            .map(|f| json!({"name":f.name,"size":f.size}))
            .collect();
        let versions: Vec<_> = self
            .editions
            .iter()
            .filter(|v| v.version >= self.public_from)
            .map(|v| json!({"version":v.version,"published":v.published}))
            .collect();
        Ok(json!({"title":e.content.title,"note":e.content.note,
            "version":e.version,"published":e.published,"versions":versions,
            "materials":materials,"files":files,"downloads":self.downloads}))
    }
}

/// The private inbox persists task locators only. No raw visitor messages,
/// link secrets, filenames or visitor identities are part of a work archive.
type Index = BTreeMap<String, Vec<(u64, String, String)>>;
fn read(s: &WorkspaceSnapshot) -> Index {
    s.projects
        .get("delivery")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}
pub fn inbox(s: &WorkspaceSnapshot) -> Vec<(u64, String, String)> {
    read(s).into_values().flatten().collect()
}
pub fn update_inbox(s: &mut WorkspaceSnapshot, key: &str, record: Option<&Record>) -> bool {
    let mut index = read(s);
    let mut rows = vec![];
    if let Some(r) = record.filter(|r| r.revoked.is_none()) {
        for f in r.feedback.iter().filter(|f| !f.resolved) {
            let Some((doc, field)) = r
                .edition(f.version)
                .and_then(|e| e.content.target(&f.anchor))
            else {
                continue;
            };
            if s.docs.iter().any(|d| d.id == doc.doc && !d.trashed) {
                rows.push((
                    doc.doc,
                    f.id.clone(),
                    format!("{} V{} · {}", f.decision.label(), f.version, field.label),
                ));
            }
        }
    }
    if rows.is_empty() {
        if index.remove(key).is_none() {
            return false;
        }
    } else if index.get(key) == Some(&rows) {
        return false;
    } else {
        index.insert(key.to_string(), rows);
    }
    if index.is_empty() {
        s.projects.remove("delivery");
    } else {
        s.projects
            .insert("delivery".into(), serde_json::json!(index));
    }
    true
}
