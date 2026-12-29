//! Knowledge lifecycle and the local retrieval-policy executor. Suggestions,
//! experiments and approval are separate operations. No input becomes shell code.
use super::{digest, load, notebooks, now, quality, save, try_load, Evidence};
use crate::WorkspaceSnapshot;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub mod external;
mod policy;
pub use policy::*;
#[cfg(test)]
mod tests;

pub type Outcome<T> = Result<T, String>;
pub type Ref = (String, String);
const AREA: &str = "evolution";
const MAX: usize = 512;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Ledger {
    pub reports: Vec<Signal>,
    pub proposals: Vec<external::Proposal>,
    pub receipts: Vec<external::Receipt>,
    pub lessons: Vec<Lesson>,
    pub patches: Vec<Patch>,
    pub notices: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Signal {
    pub group: String,
    pub category: String,
    pub summary: String,
    pub release: String,
    pub recipient: String,
    #[serde(default)]
    pub impact: String,
    #[serde(default)]
    pub reproduce: String,
    pub at: i64,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Success,
    Regression,
    Environment,
    Timeout,
    Cancelled,
}
impl Kind {
    pub fn next(self) -> Self {
        match self {
            Self::Success => Self::Regression,
            Self::Regression => Self::Environment,
            Self::Environment => Self::Timeout,
            Self::Timeout => Self::Cancelled,
            Self::Cancelled => Self::Success,
        }
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    #[default]
    Candidate,
    Reviewed,
    Verified,
    Enabled,
    Retired,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Lesson {
    pub id: String,
    pub notebook: String,
    pub receipt: String,
    pub goal: String,
    pub baseline: String,
    pub revision: String,
    pub environment: String,
    pub attempts: String,
    pub diff: String,
    pub result: String,
    pub check: String,
    pub rollback: String,
    pub kind: Kind,
    pub stage: Stage,
    pub refs: Vec<Ref>,
    pub verified_by: Option<u64>,
    pub created: i64,
    pub history: Vec<String>,
}
pub fn read(s: &WorkspaceSnapshot, w: u64) -> Ledger {
    load(s, w, AREA)
}
fn owner(s: &WorkspaceSnapshot, w: u64) -> Outcome<()> {
    if !s
        .workspaces
        .iter()
        .any(|ws| ws.id == w && ws.owner_id == s.user.id)
    {
        return Err("Only the workspace owner can authorize this operation".into());
    }
    Ok(())
}
fn change<T>(
    s: &mut WorkspaceSnapshot,
    w: u64,
    f: impl FnOnce(&mut Ledger) -> Outcome<T>,
) -> Outcome<T> {
    owner(s, w)?;
    let mut state: Ledger = try_load(s, w, AREA)?;
    let answer = f(&mut state)?;
    save(s, w, AREA, &state)?;
    Ok(answer)
}
fn scrub(text: &str) -> String {
    text.split_whitespace()
        .map(|part| {
            let p = part.to_lowercase();
            if part.contains('@')
                || part.contains("://")
                || part.len() > 150
                || [
                    "password",
                    "passwd",
                    "secret",
                    "token",
                    "authorization",
                    "bearer",
                    "ol_pat_",
                    "sk-",
                    "ola_",
                    "ghp_",
                    "/users/",
                    "/home/",
                    "密钥",
                    "密码",
                ]
                .iter()
                .any(|k| p.contains(k))
                || part
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|v| v.len() >= 24 || v.len() >= 7 && v.bytes().all(|x| x.is_ascii_digit()))
            {
                "[…]"
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(800)
        .collect()
}

pub fn record_signal(
    s: &mut WorkspaceSnapshot,
    w: u64,
    category: &str,
    text: &str,
    release: &str,
    recipient: &str,
) -> Outcome<String> {
    report_signal(
        s,
        w,
        SignalInput {
            category,
            text,
            release,
            recipient,
            impact: "",
            reproduce: "",
        },
    )
}

pub struct SignalInput<'a> {
    pub category: &'a str,
    pub text: &'a str,
    pub release: &'a str,
    pub recipient: &'a str,
    pub impact: &'a str,
    pub reproduce: &'a str,
}
pub fn report_signal(s: &mut WorkspaceSnapshot, w: u64, input: SignalInput<'_>) -> Outcome<String> {
    let SignalInput {
        category,
        text,
        release,
        recipient,
        impact,
        reproduce,
    } = input;
    if !matches!(category, "feedback" | "ci" | "performance" | "incident") {
        return Err("Invalid category".into());
    }
    let summary = scrub(text);
    if summary.is_empty() || summary == "[…]" {
        return Err("Add a sanitized summary".into());
    }
    let fingerprint: String = summary
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphabetic())
        .collect();
    let group = digest(&format!("{category}:{fingerprint}"));
    change(s, w, |l| {
        if l.reports.len() >= MAX {
            return Err("Feedback register full".into());
        }
        l.reports.push(Signal {
            group: group.clone(),
            category: category.into(),
            summary,
            release: scrub(release),
            recipient: scrub(recipient),
            impact: scrub(impact),
            reproduce: scrub(reproduce),
            at: now(),
        });
        Ok(group)
    })
}
pub fn groups(state: &Ledger) -> Vec<(usize, &Signal)> {
    let mut groups = BTreeMap::new();
    for row in &state.reports {
        groups.entry(&row.group).or_insert((0usize, row)).0 += 1
    }
    let mut out = groups.into_values().collect::<Vec<_>>();
    out.sort_by_key(|(count, s)| std::cmp::Reverse((*count, s.at)));
    out
}

pub fn propose(
    s: &mut WorkspaceSnapshot,
    w: u64,
    mut item: Lesson,
    sources: &[Evidence],
) -> Outcome<String> {
    if item.goal.trim().is_empty() || item.result.trim().is_empty() {
        return Err("Add a goal and an observed outcome".into());
    }
    for v in [
        &mut item.goal,
        &mut item.result,
        &mut item.attempts,
        &mut item.diff,
        &mut item.environment,
        &mut item.check,
        &mut item.rollback,
        &mut item.baseline,
        &mut item.revision,
    ] {
        *v = scrub(v);
    }
    // IDs and hashes only. A receipt in the UI cannot substitute for live evidence.
    if item.receipt.len() > 96
        || !item
            .receipt
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    {
        return Err("Invalid receipt".into());
    }
    item.refs = sources
        .iter()
        .filter(|e| !e.stale && notebooks::verify(s, w, &item.notebook, e))
        .map(quality::revision)
        .take(10)
        .collect();
    item.refs.sort();
    item.refs.dedup();
    item.id = digest(
        &serde_json::to_string(&(
            &item.notebook,
            &item.goal,
            &item.revision,
            &item.result,
            &item.refs,
        ))
        .map_err(|e| e.to_string())?,
    );
    item.stage = Stage::Candidate;
    item.verified_by = None;
    item.created = now();
    item.history = vec![format!("{} · candidate", item.created)];
    change(s, w, |l| {
        if l.lessons
            .iter()
            .any(|old| old.id == item.id || !item.receipt.is_empty() && item.receipt == old.receipt)
        {
            return Err("Duplicate task or evidence".into());
        }
        if l.lessons.len() >= MAX {
            return Err("Experience register full".into());
        }
        let id = item.id.clone();
        l.lessons.push(item);
        Ok(id)
    })
}

fn refs_current(s: &WorkspaceSnapshot, w: u64, lesson: &Lesson) -> bool {
    if lesson.refs.is_empty() {
        return false;
    }
    let live = notebooks::current_refs(s, w, &lesson.notebook);
    lesson.refs.iter().all(|r| live.contains(r))
}
pub fn conflicting(l: &Ledger, item: &Lesson) -> bool {
    l.lessons.iter().any(|old| {
        old.id != item.id
            && old.notebook == item.notebook
            && old.goal.eq_ignore_ascii_case(&item.goal)
            && old.revision == item.revision
            && old.result != item.result
            && old.stage == Stage::Enabled
    })
}
pub fn advance(
    s: &mut WorkspaceSnapshot,
    w: u64,
    id: &str,
    step: Stage,
    reason: &str,
) -> Outcome<()> {
    let user = s.user.id;
    let ledger: Ledger = try_load(s, w, AREA)?;
    let item = ledger
        .lessons
        .iter()
        .find(|r| r.id == id)
        .ok_or("Unknown candidate")?;
    if !matches!(
        (item.stage, step),
        (Stage::Candidate, Stage::Reviewed)
            | (Stage::Reviewed, Stage::Verified)
            | (Stage::Verified, Stage::Enabled)
            | (_, Stage::Retired)
    ) || item.stage == Stage::Retired
    {
        return Err("Refresh the current review step".into());
    }
    if matches!(step, Stage::Enabled | Stage::Verified) {
        if !matches!(item.kind, Kind::Success | Kind::Regression) {
            return Err("Execution conditions are not evidence of a defect".into());
        }
        if item.revision.is_empty()
            || item.check.is_empty()
            || reason.trim().is_empty()
            || !refs_current(s, w, item)
        {
            return Err(
                "Verify a current source, revision and check result before enabling".into(),
            );
        }
        if conflicting(&ledger, item) {
            return Err("Resolve the conflicting active record first".into());
        }
    }
    if step == Stage::Retired && reason.trim().is_empty() {
        return Err("A withdrawal reason is required".into());
    }
    change(s, w, |l| {
        let item = l
            .lessons
            .iter_mut()
            .find(|x| x.id == id)
            .ok_or("Unknown experience")?;
        item.stage = step;
        if step == Stage::Verified {
            item.verified_by = Some(user)
        }
        item.history
            .push(format!("{} · {step:?} · {}", now(), scrub(reason)));
        Ok(())
    })
}

/// Invalidate lessons scoped to one dependency version only. The owner
/// must repeat the review and verification steps even if a version returns.
pub fn invalidate_revision(
    s: &mut WorkspaceSnapshot,
    w: u64,
    book: &str,
    version: &str,
    reason: &str,
) -> Outcome<usize> {
    if version.trim().is_empty() || reason.trim().is_empty() {
        return Err("Enter the previous dependency version and reason".into());
    }
    change(s, w, |ledger| {
        let mut n = 0;
        let entry = format!("{} · {} · {}", now(), scrub(version), scrub(reason));
        for item in ledger.lessons.iter_mut().filter(|l| {
            l.notebook == book
                && l.revision == version.trim()
                && matches!(l.stage, Stage::Verified | Stage::Enabled)
        }) {
            item.stage = Stage::Reviewed;
            item.verified_by = None;
            item.history.push(entry.clone());
            n += 1;
        }
        if n == 0 {
            return Err("No matching enabled or verified lessons".into());
        }
        ledger.notices.push(entry);
        if ledger.notices.len() > MAX {
            ledger.notices.drain(..ledger.notices.len() - MAX);
        }
        Ok(n)
    })
}

pub fn recall(s: &WorkspaceSnapshot, w: u64, book: &str, query: &str) -> Vec<Lesson> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return vec![];
    }
    let mut candidates = read(s, w)
        .lessons
        .into_iter()
        .rev()
        .filter(|l| {
            l.stage == Stage::Enabled
                && l.verified_by.is_some()
                && l.notebook == book
                && matches!(l.kind, Kind::Success | Kind::Regression)
                && (l.goal.to_lowercase().contains(&query)
                    || query.contains(&l.goal.to_lowercase()))
        })
        .take(16)
        .collect::<Vec<_>>();
    candidates.retain(|l| refs_current(s, w, l));
    candidates
}

pub fn withdraw(
    s: &mut WorkspaceSnapshot,
    w: u64,
    keys: &BTreeSet<Ref>,
    why: &str,
) -> Outcome<usize> {
    change(s, w, |l| {
        let mut n = 0;
        let affected: Vec<_> = l
            .patches
            .iter()
            .filter(|p| {
                p.state != Rollout::Reverted
                    && (keys.contains(&p.target)
                        || p.holdout.as_ref().is_some_and(|m| keys.contains(&m.source)))
            })
            .map(|p| p.id.clone())
            .collect();
        for id in affected {
            policy::retire(l, &id, why)?;
        }
        for item in &mut l.lessons {
            if item.stage != Stage::Retired && item.refs.iter().any(|r| keys.contains(r)) {
                item.stage = Stage::Retired;
                item.history.push(format!("{} · {}", now(), scrub(why)));
                n += 1;
            }
        }
        Ok(n)
    })
}
