//! Server-side grants for independent knowledge consumers. Only server storage
//! contains this state. Snapshots, exports and real-time deltas never carry it.
use super::{digest, notebooks, Evidence};
use crate::WorkspaceSnapshot;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

mod protocol;
pub use protocol::{rpc, tools, ClientOp, OwnerOp, OwnerRequest, Wire};

const PENDING_TTL: i64 = 600;
const MAX_PENDING: usize = 8;
const MAX_RECEIPTS: usize = 64;
const MAX_PROPOSALS: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    BadRequest,
    Denied,
    Stale,
    Full,
    Missing,
    Storage,
}
impl Fault {
    pub fn status(self) -> u16 {
        match self {
            Self::BadRequest => 400,
            Self::Denied => 403,
            Self::Stale => 409,
            Self::Full => 429,
            Self::Missing => 404,
            Self::Storage => 503,
        }
    }
    pub fn message(self) -> &'static str {
        match self {
            Self::BadRequest => "Invalid request",
            Self::Denied => "Grant not available for this request",
            Self::Stale => "Source or permission changed. Preview again",
            Self::Full => "Pending review limit reached",
            Self::Missing => "Not found",
            Self::Storage => "Storage unavailable",
        }
    }
}
pub type Result<T> = std::result::Result<T, Fault>;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Manual,
    #[default]
    Review,
    Auto,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    pub task: String,
    #[serde(default)]
    pub lessons: bool,
    #[serde(default)]
    pub graph: bool,
    pub model: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub max_bytes: Option<usize>,
    #[serde(default)]
    pub max_tokens: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub docs: BTreeSet<u64>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Grant {
    pub id: String,
    pub workspace: u64,
    pub notebook: String,
    pub name: String,
    pub model: String,
    pub mode: Mode,
    pub expires: i64,
    pub propose: bool,
    pub lessons: bool,
    pub revoked: bool,
    next: u64,
    pending: Vec<Pending>,
    receipts: Vec<Receipt>,
    proposals: Vec<Proposal>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Pending {
    id: String,
    fingerprint: String,
    until: i64,
    query: Query,
    approved: Option<BTreeSet<String>>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Reference {
    id: String,
    revision: String,
    doc: u64,
}

#[derive(Serialize, Deserialize, Clone)]
struct Receipt {
    id: String,
    grant: String,
    workspace: u64,
    notebook: String,
    model: String,
    mode: Mode,
    at: i64,
    bytes: usize,
    evidence: Vec<Reference>,
    fingerprint: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub receipt: String,
    pub goal: String,
    pub summary: String,
    pub result: String,
}

/// A capability can only narrow the server-verified rights of its issuer.
pub struct Scope<'a> {
    pub snapshot: &'a WorkspaceSnapshot,
    pub workspace: u64,
    pub owner: bool,
    pub allowed: BTreeSet<u64>,
    pub now: i64,
}

fn valid(value: &str, len: usize) -> bool {
    !value.trim().is_empty() && value.len() <= len && !value.chars().any(char::is_control)
}
fn clean(value: &str, len: usize) -> bool {
    let lower = value.to_ascii_lowercase();
    valid(value, len)
        && ![
            "bearer ",
            "authorization:",
            "password=",
            "password:",
            "secret=",
            "token=",
            "api_key",
            "api-key",
            "private key",
            "ola_",
            "ol_pat_",
            "sk-",
            "access_key",
            "://",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
        && !value.split_whitespace().any(|part| {
            part.len() >= 32
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
}

impl Query {
    fn budget(&self) -> Result<usize> {
        if !valid(&self.task, 1024)
            || !valid(&self.model, 128)
            || self.files.len() > 24
            || self.docs.len() > 64
            || self.branch.len() > 160
            || self.branch.chars().any(char::is_control)
            || self.files.iter().any(|s| {
                !valid(s, 240)
                    || s.starts_with(['/', '\\'])
                    || s.contains(':')
                    || s.split(['/', '\\']).any(|p| p == "..")
            })
            || self.limit == Some(0)
            || self.max_tokens == Some(0)
            || self.max_bytes == Some(0)
        {
            return Err(Fault::BadRequest);
        }
        // No provider tokenizer is required: cap serialized evidence bytes by
        // the caller's token count as a conservative bound for byte-level BPE.
        Ok(self
            .max_bytes
            .unwrap_or(8192)
            .min(self.max_tokens.unwrap_or(8192))
            .min(32_768))
    }
}

impl Scope<'_> {
    fn check(&self, notebook: &str) -> Result<()> {
        if !self
            .snapshot
            .workspaces
            .iter()
            .any(|ws| ws.id == self.workspace)
            || (!self.owner && (self.allowed.is_empty() || !notebook.is_empty()))
            || (!notebook.is_empty()
                && !notebooks::list(self.snapshot, self.workspace)
                    .iter()
                    .any(|(id, _)| id == notebook))
        {
            return Err(Fault::Denied);
        }
        Ok(())
    }

    fn collect(&self, grant: &Grant, q: &Query) -> Result<Vec<Evidence>> {
        self.check(&grant.notebook)?;
        if q.model != grant.model || !q.docs.is_subset(&self.allowed) {
            return Err(Fault::Denied);
        }
        let budget = q.budget()?;
        let permitted =
            |id| self.allowed.contains(&id) && (q.docs.is_empty() || q.docs.contains(&id));
        let filtered;
        let s = if !self.owner || !q.docs.is_empty() {
            let mut s = self.snapshot.clone();
            // Preserve visible ancestors for folder exclusions. A shared
            // subtree can start below a private parent; never include its name.
            s.docs.retain(|d| {
                d.workspace_id == self.workspace
                    && !d.trashed
                    && self.allowed.contains(&d.id)
                    && (d.kind == "folder" || permitted(d.id))
            });
            for d in &mut s.docs {
                if d.parent_id.is_some_and(|id| !self.allowed.contains(&id)) {
                    d.parent_id = None;
                }
            }
            s.doc_contents.retain(|c| permitted(c.doc_id));
            s.sheets.retain(|c| permitted(c.doc_id));
            s.slides.retain(|c| permitted(c.doc_id));
            s.bases.retain(|c| permitted(c.doc_id));
            s.boards.retain(|c| permitted(c.doc_id));
            s.attachments.clear();
            s.noema = Default::default();
            let mut library = notebooks::Library::read(&s, self.workspace);
            library.books.retain(|b| b.id == grant.notebook);
            for b in &mut library.books {
                b.sources
                    .retain(|source| source.doc_id != 0 && permitted(source.doc_id));
            }
            library.saved.retain(|note| permitted(note.doc_id));
            // The quality index holds withdrawal decisions. Those must apply
            // equally when a member retrieves a shared folder.
            let quality = format!("hub:{}:quality", self.workspace);
            s.projects.retain(|key, _| key == &quality);
            library
                .write(&mut s, self.workspace)
                .map_err(|_| Fault::Denied)?;
            filtered = s;
            &filtered
        } else {
            self.snapshot
        };
        let mut rows = if q.lessons {
            if !self.owner || !grant.lessons || !q.docs.is_empty() {
                return Err(Fault::Denied);
            }
            super::evolution::recall(s, self.workspace, &grant.notebook, &q.task)
                .into_iter()
                .map(|lesson| Evidence {
                    id: format!("lesson:{}", lesson.id),
                    doc_id: 0,
                    title: lesson.goal,
                    kind: "experience".into(),
                    revision: lesson.revision,
                    locator: serde_json::to_string(&lesson.refs).unwrap_or_default(),
                    snippet: format!("{}\n{}", lesson.result, lesson.check),
                    reason: format!("Verified · {:?}", lesson.kind),
                    score: 100,
                    audience: "private".into(),
                    stale: false,
                })
                .collect()
        } else {
            notebooks::recall(s, self.workspace, &grant.notebook, &q.task, 40)
        };
        let visible = |e: &Evidence| {
            !e.stale
                && !e.snippet.trim().is_empty()
                && if e.doc_id == 0 {
                    self.owner && (q.lessons || !grant.notebook.is_empty()) && q.docs.is_empty()
                } else {
                    permitted(e.doc_id)
                }
        };
        rows.retain(visible);
        if q.graph {
            // Derive a few expansion terms only from evidence already authorized.
            // Every hop queries the same filtered snapshot and grant.
            for term in super::codegraph::query_terms(&rows) {
                if term.eq_ignore_ascii_case(&q.task) {
                    continue;
                }
                let more = notebooks::recall(s, self.workspace, &grant.notebook, &term, 16);
                rows.extend(more.into_iter().filter(visible));
            }
            rows = super::codegraph::query_graph(&rows, &q.task, q.limit.unwrap_or(5).min(12));
        }
        for e in &mut rows {
            let related_file = q.files.iter().any(|path| {
                let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
                !name.is_empty()
                    && (name == e.title || e.locator.contains(path) || e.snippet.contains(name))
            });
            if related_file {
                e.score = e.score.saturating_add(100);
                e.reason.push_str(" · changed file");
            }
            if !q.branch.trim().is_empty()
                && (e.locator.contains(&q.branch) || e.snippet.contains(&q.branch))
            {
                e.score = e.score.saturating_add(40);
                e.reason.push_str(" · branch match");
            }
        }
        rows.sort_by(|a, b| b.score.cmp(&a.score).then(a.id.cmp(&b.id)));
        let mut picked = Vec::new();
        let limit = q.limit.unwrap_or(5).min(12);
        let mut size = 2usize;
        for row in rows {
            if picked.len() == limit {
                break;
            }
            if picked.iter().any(|r: &Evidence| r.id == row.id) {
                continue;
            }
            let n = serde_json::to_vec(&row).map_err(|_| Fault::Storage)?.len()
                + usize::from(!picked.is_empty());
            if size + n <= budget {
                size += n;
                picked.push(row);
            }
        }
        Ok(picked)
    }
}

impl Grant {
    pub fn issue(scope: &Scope<'_>, id: String, op: OwnerOp) -> Result<Self> {
        let OwnerOp::Grant {
            name,
            notebook,
            model,
            mode,
            days,
            propose,
            lessons,
        } = op
        else {
            return Err(Fault::BadRequest);
        };
        if !valid(&name, 96)
            || !valid(&model, 128)
            || notebook.len() > 160
            || !(1..=90).contains(&days)
        {
            return Err(Fault::BadRequest);
        }
        scope.check(&notebook)?;
        if lessons && !scope.owner {
            return Err(Fault::Denied);
        }
        Ok(Self {
            id,
            workspace: scope.workspace,
            name: name.trim().into(),
            notebook,
            model: model.trim().into(),
            mode,
            expires: scope.now + days * 86400,
            propose,
            lessons,
            revoked: false,
            next: 0,
            pending: Vec::new(),
            receipts: Vec::new(),
            proposals: Vec::new(),
        })
    }

    pub fn info(&self, now: i64) -> Value {
        json!({"id":self.id,"name":self.name,"workspace":self.workspace,"notebook":self.notebook,
            "model":self.model,"mode":self.mode,"expires":self.expires,"revoked":self.revoked,
            "active":!self.revoked && self.expires>now,"propose":self.propose,"lessons":self.lessons,
            "pending":self.pending.iter().filter(|p|p.until>now).count(),"receipts":self.receipts.len(),
            "proposals":self.proposals.len()})
    }

    fn active(&self, scope: &Scope<'_>) -> Result<()> {
        if self.revoked || self.expires <= scope.now || self.workspace != scope.workspace {
            return Err(Fault::Denied);
        }
        scope.check(&self.notebook)
    }
    fn sequence(&mut self, seed: &str) -> String {
        self.next += 1;
        digest(&format!("{}:{}:{}", self.id, self.next, seed))[..32].to_owned()
    }
    fn fingerprint(&self, query: &Query, rows: &[Evidence]) -> Result<String> {
        let input = serde_json::to_string(&(
            &self.id,
            self.workspace,
            &self.notebook,
            &self.model,
            self.mode,
            self.expires,
            query,
            rows,
        ))
        .map_err(|_| Fault::Storage)?;
        Ok(digest(&input))
    }
    fn preview(&self, scope: &Scope<'_>, pending: &Pending) -> Result<Vec<Evidence>> {
        if pending.until <= scope.now {
            return Err(Fault::Stale);
        }
        let rows = scope.collect(self, &pending.query)?;
        if self.fingerprint(&pending.query, &rows)? != pending.fingerprint {
            return Err(Fault::Stale);
        }
        Ok(rows)
    }
    fn deliver(&mut self, scope: &Scope<'_>, q: &Query, evidence: Vec<Evidence>) -> Result<Value> {
        let fingerprint = self.fingerprint(q, &evidence)?;
        let bytes = serde_json::to_vec(&evidence)
            .map_err(|_| Fault::Storage)?
            .len();
        let receipt = Receipt {
            id: self.sequence(&fingerprint),
            grant: self.id.clone(),
            workspace: self.workspace,
            notebook: self.notebook.clone(),
            model: self.model.clone(),
            mode: self.mode,
            at: scope.now,
            bytes,
            evidence: evidence
                .iter()
                .map(|e| Reference {
                    id: e.id.clone(),
                    revision: e.revision.clone(),
                    doc: e.doc_id,
                })
                .collect(),
            fingerprint,
        };
        let output =
            json!({"status":"ready","expires":self.expires,"evidence":evidence,"receipt":receipt});
        self.receipts.insert(0, receipt);
        self.receipts.truncate(MAX_RECEIPTS);
        Ok(output)
    }

    pub fn client(&mut self, scope: &Scope<'_>, op: ClientOp) -> Result<Value> {
        self.active(scope)?;
        self.pending.retain(|p| p.until > scope.now);
        let graph = matches!(op, ClientOp::QueryGraph { .. });
        let lessons = matches!(op, ClientOp::Experience { .. });
        match op {
            ClientOp::Recall { mut query }
            | ClientOp::Experience { mut query }
            | ClientOp::QueryGraph { mut query } => {
                query.graph = graph;
                query.lessons = lessons;
                let evidence = scope.collect(self, &query)?;
                if evidence.is_empty() {
                    return Ok(json!({"status":"empty","evidence":[]}));
                }
                if self.mode == Mode::Auto {
                    return self.deliver(scope, &query, evidence);
                }
                let fingerprint = self.fingerprint(&query, &evidence)?;
                if let Some(p) = self
                    .pending
                    .iter()
                    .find(|p| p.fingerprint == fingerprint && p.approved.is_none())
                {
                    return Ok(json!({"status":"pending","preview":p.id,"expires":p.until}));
                }
                if self.pending.len() >= MAX_PENDING {
                    return Err(Fault::Full);
                }
                let id = self.sequence(&fingerprint);
                let until = (scope.now + PENDING_TTL).min(self.expires);
                self.pending.push(Pending {
                    id: id.clone(),
                    fingerprint,
                    until,
                    query,
                    approved: None,
                });
                Ok(json!({"status":"pending","preview":id,"expires":until}))
            }
            ClientOp::Read { preview } => {
                let idx = self
                    .pending
                    .iter()
                    .position(|p| p.id == preview)
                    .ok_or(Fault::Missing)?;
                let p = &self.pending[idx];
                let Some(ids) = &p.approved else {
                    return Ok(json!({"status":"pending","preview":preview}));
                };
                let mut rows = self.preview(scope, p)?;
                rows.retain(|e| ids.contains(&e.id));
                if rows.is_empty() {
                    return Err(Fault::Stale);
                }
                let p = self.pending.remove(idx);
                self.deliver(scope, &p.query, rows)
            }
            ClientOp::Receipts => Ok(json!({"receipts":self.visible_receipts(scope)})),
            ClientOp::Propose { proposal } => {
                if !self.propose {
                    return Err(Fault::Denied);
                }
                if !clean(&proposal.goal, 240)
                    || !clean(&proposal.summary, 800)
                    || !clean(&proposal.result, 400)
                {
                    return Err(Fault::BadRequest);
                }
                if !self
                    .visible_receipts(scope)
                    .iter()
                    .any(|r| r.id == proposal.receipt)
                {
                    return Err(Fault::Missing);
                }
                if let Some(old) = self
                    .proposals
                    .iter()
                    .find(|p| p.receipt == proposal.receipt)
                {
                    if old != &proposal {
                        return Err(Fault::Stale);
                    }
                } else {
                    if self.proposals.len() >= MAX_PROPOSALS {
                        return Err(Fault::Full);
                    }
                    self.proposals.push(proposal);
                }
                Ok(json!({"status":"submitted"}))
            }
        }
    }
    fn visible_receipts(&self, scope: &Scope<'_>) -> Vec<&Receipt> {
        self.receipts
            .iter()
            .filter(|r| {
                r.evidence.iter().all(|e| {
                    if e.doc == 0 {
                        scope.owner && (self.lessons || !self.notebook.is_empty())
                    } else {
                        scope.allowed.contains(&e.doc)
                    }
                })
            })
            .collect()
    }
    pub fn manage(&mut self, scope: &Scope<'_>, op: OwnerOp) -> Result<Value> {
        if self.workspace != scope.workspace {
            return Err(Fault::Denied);
        }
        if matches!(op, OwnerOp::Revoke) {
            self.revoked = true;
            self.pending.clear();
            self.proposals.clear();
            return Ok(json!({"grant":self.info(scope.now)}));
        }
        self.active(scope)?;
        self.pending.retain(|p| p.until > scope.now);
        match op {
            OwnerOp::Inspect => {}
            OwnerOp::Deny { preview } => {
                self.pending.retain(|p| p.id != preview);
            }
            OwnerOp::Approve { preview, selected } => {
                let idx = self
                    .pending
                    .iter()
                    .position(|p| p.id == preview)
                    .ok_or(Fault::Missing)?;
                let entry = &self.pending[idx];
                if entry.approved.is_some() {
                    return Err(Fault::Stale);
                }
                let rows = self.preview(scope, entry)?;
                let all = rows.iter().map(|e| e.id.clone()).collect::<BTreeSet<_>>();
                let ids = if self.mode == Mode::Review && selected.is_empty() {
                    all.clone()
                } else {
                    selected
                };
                if ids.is_empty() || !ids.is_subset(&all) {
                    return Err(Fault::BadRequest);
                }
                self.pending[idx].approved = Some(ids);
            }
            OwnerOp::Dismiss { receipt } => self.proposals.retain(|p| p.receipt != receipt),
            _ => return Err(Fault::BadRequest),
        }
        let pending = self
            .pending
            .iter()
            .map(|p| {
                let rows = self.preview(scope, p).ok();
                json!({"id":p.id,"expires":p.until,"task":p.query.task,"model":p.query.model,
                "branch":p.query.branch,"files":p.query.files,"approved":p.approved.is_some(),
                "stale":rows.is_none(),"evidence":rows.unwrap_or_default()})
            })
            .collect::<Vec<_>>();
        let receipts = self.visible_receipts(scope);
        let proposals = self
            .proposals
            .iter()
            .filter(|p| receipts.iter().any(|r| r.id == p.receipt))
            .collect::<Vec<_>>();
        Ok(
            json!({"grant":self.info(scope.now),"pending":pending,"receipts":receipts,"proposals":proposals}),
        )
    }
}

#[cfg(test)]
mod tests;
