//! Team grants are server records. Never deserialize them from a workspace,
//! a directory role, a migration bundle or an agent's request.
mod portable;
use crate::{DocComment, DocMeta, WorkspaceSnapshot};
pub use portable::{portable_area, sanitize_hub, sanitize_projects};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    Read,
    Comment,
    Edit,
}

impl Role {
    pub fn can_edit(self) -> bool {
        self == Self::Edit
    }

    pub fn can_comment(self) -> bool {
        matches!(self, Self::Edit | Self::Comment)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderGrant {
    pub folder: u64,
    pub title: String,
    pub role: Role,
    pub expires: i64,
    /// Separate offline opt-in. Never authorizes a model request.
    pub offline_until: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Membership {
    pub id: String,
    pub generation: u64,
    pub owner: String,
    pub member: String,
    pub workspace: u64,
    pub title: String,
    pub accepted: bool,
    pub folders: Vec<FolderGrant>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub account: String,
    pub memberships: Vec<Membership>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub doc: u64,
    pub title: String,
    pub text: String,
    pub comments: Vec<DocComment>,
    pub revision: u64,
    pub role: Role,
    pub expires: i64,
    pub offline_until: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: u64,
    pub title: String,
    pub kind: String,
    pub role: Role,
    pub expires: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Share {
    pub folder: u64,
    pub role: Role,
    pub days: u16,
    #[serde(default)]
    pub offline: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", tag = "op", deny_unknown_fields)]
pub enum Operation {
    List,
    Invite {
        member: String,
        workspace: u64,
        share: Share,
    },
    Accept {
        id: String,
        generation: u64,
    },
    Leave {
        id: String,
        generation: u64,
    },
    Revoke {
        id: String,
        generation: u64,
    },
    Share {
        id: String,
        generation: u64,
        share: Share,
    },
    Unshare {
        id: String,
        generation: u64,
        folder: u64,
    },
    Browse {
        id: String,
        generation: u64,
        #[serde(default)]
        query: String,
    },
    Read {
        id: String,
        generation: u64,
        doc: u64,
    },
    Comment {
        id: String,
        generation: u64,
        doc: u64,
        revision: u64,
        body: String,
    },
    Edit {
        id: String,
        generation: u64,
        doc: u64,
        revision: u64,
        body: String,
    },
}

impl Operation {
    pub fn target(&self) -> Option<(&str, u64)> {
        match self {
            Self::List | Self::Invite { .. } => None,
            Self::Accept { id, generation }
            | Self::Leave { id, generation }
            | Self::Revoke { id, generation }
            | Self::Share { id, generation, .. }
            | Self::Unshare { id, generation, .. }
            | Self::Browse { id, generation, .. }
            | Self::Read { id, generation, .. }
            | Self::Comment { id, generation, .. }
            | Self::Edit { id, generation, .. } => Some((id, *generation)),
        }
    }

    pub fn read_only(&self) -> bool {
        matches!(self, Self::List | Self::Browse { .. } | Self::Read { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Forbidden,
    Conflict,
    Invalid,
    TooLarge,
}

type Result<T> = std::result::Result<T, Error>;

/// Resolve membership only against the *current* parent chain. A cycle,
/// deleted ancestor, missing parent or cross-workspace edge closes access.
fn lineage(docs: &BTreeMap<u64, &DocMeta>, workspace: u64, doc: u64) -> Option<Vec<u64>> {
    let mut ids = Vec::new();
    let mut next = Some(doc);
    while let Some(id) = next {
        let d = docs.get(&id)?;
        if ids.len() >= 128
            || ids.contains(&id)
            || d.trashed
            || d.workspace_id != workspace
            || (!ids.is_empty() && d.kind != "folder")
        {
            return None;
        }
        ids.push(id);
        next = d.parent_id;
    }
    Some(ids)
}

fn index(s: &WorkspaceSnapshot) -> Result<BTreeMap<u64, &DocMeta>> {
    let map: BTreeMap<_, _> = s.docs.iter().map(|d| (d.id, d)).collect();
    if map.len() != s.docs.len() {
        return Err(Error::Forbidden);
    }
    Ok(map)
}

pub fn owned_docs(s: &WorkspaceSnapshot, workspace: u64) -> BTreeSet<u64> {
    let Ok(docs) = index(s) else {
        return BTreeSet::new();
    };
    docs.keys()
        .copied()
        .filter(|&id| lineage(&docs, workspace, id).is_some())
        .collect()
}

impl Membership {
    pub fn invite(
        id: String,
        owner: String,
        member: String,
        workspace: u64,
        share: &Share,
        s: &WorkspaceSnapshot,
        now: i64,
    ) -> Result<Self> {
        if owner == member
            || owner.is_empty()
            || member.is_empty()
            || id.is_empty()
            || workspace == 0
        {
            return Err(Error::Invalid);
        }
        let title = s
            .workspaces
            .iter()
            .find(|w| w.id == workspace)
            .ok_or(Error::Forbidden)?
            .name
            .chars()
            .take(100)
            .collect();
        let mut m = Self {
            id,
            generation: 1,
            owner,
            member,
            workspace,
            title,
            accepted: false,
            folders: Vec::new(),
        };
        m.set_share(share, s, now)?;
        Ok(m)
    }

    fn set_share(&mut self, share: &Share, s: &WorkspaceSnapshot, now: i64) -> Result<()> {
        if !(1..=365).contains(&share.days) {
            return Err(Error::Invalid);
        }
        let docs = index(s)?;
        let folder = docs
            .get(&share.folder)
            .filter(|d| d.kind == "folder")
            .ok_or(Error::Forbidden)?;
        lineage(&docs, self.workspace, folder.id).ok_or(Error::Forbidden)?;
        let expires = now + i64::from(share.days) * 86400;
        let grant = FolderGrant {
            folder: folder.id,
            title: folder.title.chars().take(120).collect(),
            role: share.role,
            expires,
            offline_until: if share.offline {
                expires.min(now + 86400)
            } else {
                0
            },
        };
        self.folders
            .retain(|f| f.folder != share.folder && f.expires > now);
        if self.folders.len() >= 128 {
            return Err(Error::TooLarge);
        }
        self.folders.push(grant);
        Ok(())
    }

    pub fn check(&self, actor: &str, op: &Operation) -> Result<()> {
        if self.owner != actor && self.member != actor {
            return Err(Error::Forbidden);
        }
        if op.target() != Some((&self.id, self.generation)) {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    /// Returns true if the row should be removed. The server persists this
    /// mutation with a generation check to invalidate pending previews.
    pub fn update(
        &mut self,
        actor: &str,
        op: &Operation,
        s: Option<&WorkspaceSnapshot>,
        now: i64,
    ) -> Result<bool> {
        self.check(actor, op)?;
        match op {
            Operation::Accept { .. }
                if actor == self.member
                    && !self.accepted
                    && self.folders.iter().any(|f| f.expires > now) =>
            {
                self.accepted = true
            }
            Operation::Leave { .. } if actor == self.member => return Ok(true),
            Operation::Revoke { .. } if actor == self.owner => return Ok(true),
            Operation::Share { share, .. } if actor == self.owner => {
                self.set_share(share, s.ok_or(Error::Invalid)?, now)?
            }
            Operation::Unshare { folder, .. } if actor == self.owner => {
                self.folders.retain(|f| f.folder != *folder);
                if self.folders.is_empty() {
                    return Ok(true);
                }
            }
            _ => return Err(Error::Forbidden),
        }
        self.generation = self.generation.checked_add(1).ok_or(Error::Invalid)?;
        Ok(false)
    }

    pub fn visible_for(&self, actor: &str, now: i64) -> Option<Self> {
        if self.owner == actor {
            return Some(self.clone());
        }
        if self.member != actor {
            return None;
        }
        let mut copy = self.clone();
        copy.folders.retain(|g| g.expires > now);
        (!copy.folders.is_empty()).then_some(copy)
    }

    /// A more specific share overrides an ancestor. Expired shares confer
    /// nothing, even when a client replays a previously valid revision.
    pub fn permissions(
        &self,
        actor: &str,
        s: &WorkspaceSnapshot,
        now: i64,
    ) -> Result<BTreeMap<u64, FolderGrant>> {
        if actor != self.member
            || !self.accepted
            || !s.workspaces.iter().any(|w| w.id == self.workspace)
        {
            return Err(Error::Forbidden);
        }
        let docs = index(s)?;
        let folders: BTreeMap<_, _> = self
            .folders
            .iter()
            .filter(|f| f.expires > now && docs.get(&f.folder).is_some_and(|d| d.kind == "folder"))
            .map(|f| (f.folder, f))
            .collect();
        let mut out = BTreeMap::new();
        for &id in docs.keys() {
            if let Some(grant) = lineage(&docs, self.workspace, id)
                .and_then(|path| path.iter().find_map(|p| folders.get(p).copied()))
            {
                out.insert(id, grant.clone());
            }
        }
        Ok(out)
    }

    pub fn browse(
        &self,
        actor: &str,
        s: &WorkspaceSnapshot,
        now: i64,
        query: &str,
    ) -> Result<Vec<Entry>> {
        if query.len() > 1024 {
            return Err(Error::TooLarge);
        }
        let q = query.trim().to_lowercase();
        let perms = self.permissions(actor, s, now)?;
        let bodies: BTreeMap<_, _> = s
            .doc_contents
            .iter()
            .filter(|d| perms.contains_key(&d.doc_id))
            .map(|d| (d.doc_id, &d.markdown))
            .collect();
        Ok(s.docs
            .iter()
            .filter_map(|d| {
                let p = perms.get(&d.id)?;
                if d.kind == "folder"
                    || (!q.is_empty()
                        && !d.title.to_lowercase().contains(&q)
                        && !bodies
                            .get(&d.id)
                            .is_some_and(|body| body.to_lowercase().contains(&q)))
                {
                    return None;
                }
                Some(Entry {
                    id: d.id,
                    title: d.title.chars().take(180).collect(),
                    kind: d.kind.clone(),
                    role: if d.kind == "doc" { p.role } else { Role::Read },
                    expires: p.expires,
                })
            })
            .take(256)
            .collect())
    }

    pub fn preview(
        &self,
        actor: &str,
        s: &WorkspaceSnapshot,
        now: i64,
        id: u64,
    ) -> Result<Preview> {
        let grant = self
            .permissions(actor, s, now)?
            .remove(&id)
            .ok_or(Error::Forbidden)?;
        let d = s
            .docs
            .iter()
            .find(|d| d.id == id && d.kind != "folder")
            .ok_or(Error::Invalid)?;
        if d.kind != "doc" {
            let (revision, text) = read_only_content(s, d)?;
            return Ok(Preview {
                doc: d.id,
                title: d.title.chars().take(180).collect(),
                text,
                revision,
                comments: Vec::new(),
                role: Role::Read,
                expires: grant.expires,
                offline_until: grant.offline_until,
            });
        }
        let content = s
            .doc_contents
            .iter()
            .find(|c| c.doc_id == id)
            .ok_or(Error::Invalid)?;
        if content.markdown.len() > 192 * 1024
            || content.comments.iter().map(|c| c.body.len()).sum::<usize>() > 192 * 1024
        {
            return Err(Error::TooLarge);
        }
        Ok(Preview {
            doc: id,
            title: d.title.chars().take(180).collect(),
            text: content.markdown.clone(),
            comments: content.comments.clone(),
            revision: content.revision,
            role: grant.role,
            expires: grant.expires,
            offline_until: grant.offline_until,
        })
    }

    pub fn apply_change(
        &self,
        actor: &str,
        s: &mut WorkspaceSnapshot,
        now: i64,
        op: &Operation,
        comment_id: u64,
    ) -> Result<u64> {
        self.check(actor, op)?;
        let (doc, rev, body, editing) = match op {
            Operation::Edit {
                doc,
                revision,
                body,
                ..
            } => (*doc, *revision, body, true),
            Operation::Comment {
                doc,
                revision,
                body,
                ..
            } => (*doc, *revision, body, false),
            _ => return Err(Error::Invalid),
        };
        let current = self.preview(actor, s, now, doc)?;
        if (editing && !current.role.can_edit()) || (!editing && !current.role.can_comment()) {
            return Err(Error::Forbidden);
        }
        if current.revision != rev {
            return Err(Error::Conflict);
        }
        if body.len() > if editing { 128 * 1024 } else { 4096 } {
            return Err(Error::TooLarge);
        }
        if body.trim().is_empty() && !editing {
            return Err(Error::Invalid);
        }
        let c = s
            .doc_contents
            .iter_mut()
            .find(|c| c.doc_id == doc)
            .ok_or(Error::Invalid)?;
        c.revision = c.revision.checked_add(1).ok_or(Error::Conflict)?;
        let timestamp = chrono::DateTime::from_timestamp(now, 0)
            .ok_or(Error::Invalid)?
            .to_rfc3339();
        if editing {
            c.markdown.clone_from(body);
        } else {
            c.comments.push(DocComment {
                id: comment_id,
                author_name: actor.to_string(),
                body: body.trim().to_owned(),
                created_at: timestamp.clone(),
            })
        }
        if let Some(meta) = s.docs.iter_mut().find(|d| d.id == doc) {
            meta.updated_at = timestamp
        }
        Ok(doc)
    }
}

/// Heterogeneous files are readable in the team browser. Editing and
/// comments are supported only when the document has a Markdown revision.
fn read_only_content(s: &WorkspaceSnapshot, d: &DocMeta) -> Result<(u64, String)> {
    let out = match d.kind.as_str() {
        "sheet" => {
            let table = s
                .sheets
                .iter()
                .find(|x| x.doc_id == d.id)
                .ok_or(Error::Invalid)?;
            let mut text = String::new();
            for sheet in &table.sheets {
                text.push_str(&sheet.title);
                text.push('\n');
                for cell in &sheet.cells {
                    text.push_str(&cell.a1);
                    text.push_str("  ");
                    text.push_str(&cell.computed);
                    text.push('\n');
                    if text.len() > 192 * 1024 {
                        return Err(Error::TooLarge);
                    }
                }
            }
            (table.revision, text)
        }
        "base" => {
            let base = s
                .bases
                .iter()
                .find(|x| x.doc_id == d.id)
                .ok_or(Error::Invalid)?;
            (
                base.revision,
                base.records
                    .iter()
                    .map(|r| format!("{} · {} · {}", r.title, r.owner, r.status.label()))
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
        "slides" => {
            let deck = s
                .slides
                .iter()
                .find(|x| x.doc_id == d.id)
                .ok_or(Error::Invalid)?;
            (
                deck.revision,
                deck.pages
                    .iter()
                    .map(|p| format!("{}\n{}\n{}", p.title, p.subtitle, p.bullets.join("\n")))
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
        "board" => {
            let board = s
                .boards
                .iter()
                .find(|x| x.doc_id == d.id)
                .ok_or(Error::Invalid)?;
            (
                board.revision,
                board
                    .nodes
                    .iter()
                    .map(|n| n.label.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
        _ => return Err(Error::Invalid),
    };
    if out.1.len() > 192 * 1024 {
        return Err(Error::TooLarge);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
