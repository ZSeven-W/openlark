//! Explicit promotion of local text into a project. Paths, original files,
//! local-to-cloud bindings and rejected changes are never part of a snapshot.
use crate::{project, WorkspaceSnapshot};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const FILE_LIMIT: usize = 2 * 1024 * 1024;
pub const TOTAL_LIMIT: usize = 32 * 1024 * 1024;
pub const MAX_FILES: usize = 4096;
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct File {
    pub path: String,
    pub body: String,
}
pub fn allowed(path: &str) -> bool {
    path.len() <= 1024
        && path.to_ascii_lowercase().ends_with(".md")
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|p| {
            !p.is_empty() && !p.starts_with('.') && !p.ends_with(['.', ' ']) && p.len() <= 255
        })
}
pub fn fingerprint(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

#[derive(Default, Debug)]
pub struct Library {
    pub files: BTreeMap<String, String>,
    pub links: BTreeMap<String, Binding>,
}
#[derive(Clone, Debug)]
pub struct Binding {
    pub id: u64,
    pub base: String,
    pub revision: u64,
}
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    pub added: Vec<String>,
    pub modified: Vec<String>,
    pub removed: Vec<String>,
    pub moves: Vec<(String, String)>,
}
impl Changes {
    pub fn empty(&self) -> bool {
        self.added.is_empty()
            && self.modified.is_empty()
            && self.removed.is_empty()
            && self.moves.is_empty()
    }
}
impl Library {
    pub fn read(files: Vec<File>) -> Result<Self, &'static str> {
        if files.len() > MAX_FILES {
            return Err("笔记数量超过限制");
        }
        let mut out = Self::default();
        let mut total = 0;
        let mut norm = BTreeSet::new();
        for f in files {
            if !allowed(&f.path) || f.body.contains('\0') {
                return Err("文件名或文本格式不支持");
            }
            total += f.body.len();
            if f.body.len() > FILE_LIMIT || total > TOTAL_LIMIT {
                return Err("笔记过大，请缩小选择范围");
            }
            if !norm.insert(f.path.to_lowercase()) {
                return Err("同名路径冲突，请先更名");
            }
            out.files.insert(f.path, f.body);
        }
        Ok(out)
    }
    pub fn diff(&self, next: &Self) -> Changes {
        let mut c = Changes::default();
        let mut candidates = BTreeMap::<String, Vec<&String>>::new();
        for (path, body) in &next.files {
            match self.files.get(path) {
                None => {
                    c.added.push(path.clone());
                    candidates.entry(fingerprint(body)).or_default().push(path);
                }
                Some(old) if old != body => c.modified.push(path.clone()),
                _ => {}
            }
        }
        let mut old = BTreeMap::<String, Vec<&String>>::new();
        for (path, body) in &self.files {
            if !next.files.contains_key(path) {
                old.entry(fingerprint(body)).or_default().push(path)
            }
        }
        for (sha, mut names) in old {
            if let (Some([to]), [from]) =
                (candidates.get(&sha).map(Vec::as_slice), names.as_slice())
            {
                c.moves.push(((*from).clone(), (*to).clone()));
                c.added.retain(|p| p != *to);
            } else {
                c.removed.extend(names.drain(..).cloned());
            }
        }
        c
    }
    pub fn accept_scan(&mut self, next: Self) {
        // Renames are presented as candidates. Never transfer the authority to
        // write to another path just because two files happen to have equal bytes.
        self.files = next.files;
        self.links.retain(|name, _| self.files.contains_key(name));
    }
    pub fn promote(
        &mut self,
        s: &mut WorkspaceSnapshot,
        selected: &[String],
        workspace: u64,
    ) -> Result<Vec<u64>, &'static str> {
        if selected.is_empty() || !s.workspaces.iter().any(|w| w.id == workspace) {
            return Err("请选择目标空间和文件");
        }
        let mut chosen = BTreeSet::new();
        let mut pending = Vec::new();
        for name in selected {
            let body = self.files.get(name).ok_or("请重新选择文件")?;
            if !chosen.insert(name) || self.links.contains_key(name) {
                return Err("已经关联的笔记请先比较版本");
            }
            let title = name
                .rsplit('/')
                .next()
                .and_then(|n| n.get(..n.len().saturating_sub(3)))
                .filter(|s| !s.trim().is_empty())
                .ok_or("无效标题")?;
            pending.push((name, title, body));
        }
        let mut draft = s.clone();
        let mut refs = Vec::new();
        for (name, title, body) in pending {
            let id = project::add_note(&mut draft, None, title, body);
            if let Some(d) = draft.docs.last_mut() {
                d.workspace_id = workspace;
                if let Some(dest) = draft.workspaces.iter().find(|w| w.id == workspace) {
                    d.location = dest.name.clone()
                }
            }
            refs.push((
                name.clone(),
                Binding {
                    id,
                    base: body.clone(),
                    revision: 1,
                },
            ));
        }
        if serde_json::to_vec(&draft)
            .map_err(|_| "无法验证文档大小")?
            .len()
            > 64 * 1024 * 1024
        {
            return Err("超过工作区快照上限");
        }
        *s = draft;
        let ids = refs.iter().map(|(_, r)| r.id).collect();
        self.links.extend(refs);
        Ok(ids)
    }
}
pub fn journal(
    s: &mut WorkspaceSnapshot,
    workspace: u64,
    date: &str,
    template: &str,
    body: &str,
    source: &str,
) -> Result<u64, &'static str> {
    if !s.workspaces.iter().any(|w| w.id == workspace) {
        return Err("工作区已变更");
    }
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| "请输入 YYYY-MM-DD")?
        .to_string();
    let key = format!("daily/{workspace}/{date}");
    if body.len() > FILE_LIMIT || template.len() > 65536 {
        return Err("内容过长");
    }
    let existing = s.projects.get(&key).and_then(|v| v.as_u64()).filter(|&id| {
        s.docs.iter().any(|d| {
            d.id == id
                && d.workspace_id == workspace
                && d.kind == "doc"
                && !d.trashed
                && d.title == date
        }) && s.doc_contents.iter().any(|c| c.doc_id == id)
    });
    let id = existing.unwrap_or_else(|| {
        let head = if template.trim().is_empty() {
            format!("# {date}\n")
        } else {
            template.replace("{{date}}", &date)
        };
        let id = project::add_note(s, None, &date, &head);
        if let Some(d) = s.docs.last_mut() {
            d.workspace_id = workspace;
            d.pinned = true;
        }
        s.projects.insert(key, id.into());
        id
    });
    if !body.trim().is_empty() {
        let c = s
            .doc_contents
            .iter_mut()
            .find(|c| c.doc_id == id)
            .ok_or("笔记不存在")?;
        c.markdown.push_str("\n\n");
        c.markdown.push_str(body);
        if !source.trim().is_empty() {
            c.markdown.push_str("\n\n> ");
            c.markdown.push_str(source.trim());
        }
        c.revision = c.revision.saturating_add(1);
        if let Some(d) = s.docs.iter_mut().find(|d| d.id == id) {
            d.updated_at = project::today()
        }
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn files(items: &[(&str, &str)]) -> Library {
        Library::read(
            items
                .iter()
                .map(|(p, b)| File {
                    path: p.to_string(),
                    body: b.to_string(),
                })
                .collect(),
        )
        .unwrap()
    }
    fn snap() -> WorkspaceSnapshot {
        crate::hosted::workspace(None, "Demo".into(), "2027-01-01".into())
    }
    #[test]
    fn never_sync_unselected_text_or_paths() {
        let mut local = files(&[("private/A.md", "allowed"), ("private/B.md", "sensitive")]);
        let mut s = snap();
        assert!(local
            .promote(&mut s, &["private/A.md".into(), "missing".into()], 1)
            .is_err());
        assert!(s.docs.is_empty());
        local.promote(&mut s, &["private/A.md".into()], 1).unwrap();
        let serialized = serde_json::to_string(&s).unwrap();
        assert!(
            !serialized.contains("private")
                && !serialized.contains("sensitive")
                && serialized.contains("allowed")
        );
        assert!(local.promote(&mut s, &["private/A.md".into()], 1).is_err());
    }
    #[test]
    fn scan_preview_handles_ambiguous_renames() {
        let old = files(&[("a/a.md", "1"), ("b.md", "x"), ("c.md", "2"), ("d.md", "2")]);
        let new = files(&[("z/a.md", "1"), ("b.md", "y"), ("new.md", "2")]);
        let diff = old.diff(&new);
        assert_eq!(diff.moves, vec![("a/a.md".into(), "z/a.md".into())]);
        assert_eq!(diff.added, vec!["new.md"]);
        assert_eq!(diff.removed.len(), 2);
        assert_eq!(diff.modified, vec!["b.md"]);
        for path in [
            "../a.md",
            ".git/a.md",
            "folder/.secret.md",
            "/a.md",
            "e:\\foo.md",
            "a.xyz",
        ] {
            assert!(!allowed(path));
        }
    }
    #[test]
    fn two_local_creations_must_not_retarget_a_private_journal() {
        let base = snap();
        let mut local = base.clone();
        let mut other = base.clone();
        let diary = journal(&mut local, 1, "2027-01-01", "", "draft", "").unwrap();
        let peer = project::add_note(&mut other, None, "Customer note", "public");
        assert_eq!(diary, peer);
        assert!(crate::cloud_changes::reconcile(&base, &local, &other).is_none());
        other.projects.clone_from(&local.projects);
        let fresh = journal(&mut other, 1, "2027-01-01", "", "private", "").unwrap();
        assert_ne!(fresh, peer);
        assert_eq!(other.doc_contents[0].markdown, "public");
    }
    #[test]
    fn journal_is_scoped_and_reuses_the_same_note() {
        let mut s = snap();
        assert!(journal(&mut s, 1, "2027-02-29", "", "", "").is_err());
        let a = journal(&mut s, 1, "2028-02-29", "## {{date}}", "first", "notes").unwrap();
        assert_eq!(a, journal(&mut s, 1, "2028-02-29", "", "next", "").unwrap());
        assert_eq!(
            s.doc_contents[0].markdown,
            "## 2028-02-29\n\nfirst\n\n> notes\n\nnext"
        );
    }
}
