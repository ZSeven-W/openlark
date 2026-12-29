//! The built-in executor can only append a bounded search alias. It cannot
//! grant access, run a program, change the original documents or deploy code.
use super::*;

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rollout {
    #[default]
    Draft,
    Tested,
    Canary,
    Live,
    Reverted,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Measurement {
    pub baseline_hit: bool,
    pub candidate_hit: bool,
    pub baseline_bytes: usize,
    pub candidate_bytes: usize,
    pub baseline_us: i64,
    pub candidate_us: i64,
    pub candidate_digest: String,
    pub source: Ref,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Patch {
    pub id: String,
    pub notebook: String,
    pub signal: String,
    pub owner: u64,
    pub trigger: String,
    pub expand: String,
    pub motivation: String,
    pub target: Ref,
    pub created: i64,
    pub baseline: String,
    pub state: Rollout,
    pub training: Option<Measurement>,
    pub holdout: Option<Measurement>,
    pub training_hash: String,
    pub approved_by: Option<u64>,
    pub approved_at: i64,
    pub percent: u8,
    pub attempts: usize,
    pub misses: usize,
    pub last_change: String,
}

fn safe(v: &str) -> bool {
    (2..=64).contains(&v.chars().count())
        && v.chars().all(|c| c.is_alphanumeric() || " _-".contains(c))
        && scrub(v) == v
}
fn rule_key(p: &Patch) -> String {
    digest(
        &serde_json::to_string(&(
            &p.notebook,
            &p.trigger,
            &p.expand,
            &p.target,
            &p.baseline,
            p.owner,
            p.created,
        ))
        .unwrap_or_default(),
    )
}
fn current(p: &Patch, s: &WorkspaceSnapshot, w: u64) -> bool {
    if p.id != rule_key(p)
        || !s
            .workspaces
            .iter()
            .any(|v| v.id == w && v.owner_id == p.owner)
        || !safe(&p.trigger)
        || !safe(&p.expand)
    {
        return false;
    }
    let refs = notebooks::current_refs(s, w, &p.notebook);
    refs.contains(&p.target) && p.holdout.as_ref().is_none_or(|r| refs.contains(&r.source))
}
fn released(p: &Patch, s: &WorkspaceSnapshot, w: u64) -> bool {
    matches!(p.state, Rollout::Canary | Rollout::Live)
        && p.approved_by == Some(p.owner)
        && p.training
            .as_ref()
            .is_some_and(|m| m.candidate_hit && m.candidate_digest == p.id)
        && p.holdout
            .as_ref()
            .is_some_and(|m| m.candidate_hit && m.candidate_digest == p.id)
        && current(p, s, w)
}
fn cohort(p: &Patch, query: &str) -> bool {
    query.to_lowercase().contains(&p.trigger)
        && u16::from_str_radix(&digest(&format!("{}:{query}", p.id))[..4], 16).unwrap_or(100) % 100
            < u16::from(p.percent.min(100))
}

pub fn tune(s: &WorkspaceSnapshot, w: u64, book: &str, query: &str) -> String {
    if query.trim().is_empty() {
        return query.into();
    }
    let state = read(s, w);
    let candidate = state
        .patches
        .iter()
        .rev()
        .find(|p| p.notebook == book && cohort(p, query) && released(p, s, w));
    candidate.map_or_else(|| query.into(), |p| format!("{query} {}", p.expand))
}

pub struct Draft<'a> {
    pub notebook: &'a str,
    pub signal: &'a str,
    pub trigger: &'a str,
    pub expand: &'a str,
    pub motivation: &'a str,
    pub target: &'a Evidence,
}

pub fn draft(s: &mut WorkspaceSnapshot, w: u64, d: Draft<'_>) -> Outcome<String> {
    if !safe(d.trigger.trim())
        || !safe(d.expand.trim())
        || d.trigger.trim().eq_ignore_ascii_case(d.expand.trim())
        || d.motivation.trim().is_empty()
    {
        return Err("Use distinct terms of 2–64 letters and describe the change".into());
    }
    if d.target.stale
        || !notebooks::verify(s, w, d.notebook, d.target)
        || !d
            .target
            .snippet
            .to_lowercase()
            .contains(&d.expand.trim().to_lowercase())
    {
        return Err("Choose a current source that contains the expansion term".into());
    }
    let user = s.user.id;
    change(s, w, |l| {
        if l.patches.len() >= 128 {
            return Err("Patch register full".into());
        }
        if !d.signal.is_empty() && !l.reports.iter().any(|r| r.group == d.signal) {
            return Err("Unknown feedback".into());
        }
        let mut proposal = Patch {
            notebook: d.notebook.into(),
            signal: d.signal.into(),
            owner: user,
            trigger: d.trigger.trim().to_lowercase(),
            expand: d.expand.trim().to_owned(),
            motivation: scrub(d.motivation),
            target: quality::revision(d.target),
            created: now(),
            baseline: l
                .patches
                .iter()
                .rev()
                .find(|p| p.notebook == d.notebook && p.state == Rollout::Live)
                .map(|p| p.id.clone())
                .unwrap_or_default(),
            ..Default::default()
        };
        proposal.id = rule_key(&proposal);
        if l.patches.iter().any(|p| p.id == proposal.id) {
            return Err("Duplicate proposal".into());
        }
        let id = proposal.id.clone();
        l.patches.push(proposal);
        Ok(id)
    })
}

impl Patch {
    pub fn diff(&self) -> String {
        format!(
            "--- baseline/recall.json\n+++ candidate/recall.json\n@@ notebook {} @@\n+ {}",
            self.notebook,
            serde_json::json!({"includes":self.trigger,"add":self.expand,"limit":5})
        )
    }
}
fn find<'a>(l: &'a mut Ledger, id: &str) -> Outcome<&'a mut Patch> {
    l.patches
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or("Missing proposal".into())
}
fn measure(s: &WorkspaceSnapshot, w: u64, p: &Patch, q: &str, r: &Ref) -> (bool, usize, i64) {
    let now = chrono::Utc::now().timestamp_micros();
    let rows = notebooks::recall(s, w, &p.notebook, q, 5);
    let us = (chrono::Utc::now().timestamp_micros() - now).max(0);
    (
        rows.iter().any(|e| &quality::revision(e) == r),
        rows.iter().map(|e| e.snippet.len()).sum(),
        us,
    )
}

/// Only a cloned workspace receives the candidate search rule during evaluation.
pub fn evaluate(
    s: &mut WorkspaceSnapshot,
    w: u64,
    id: &str,
    q: &str,
    holdout: bool,
) -> Outcome<Measurement> {
    owner(s, w)?;
    let mut l: Ledger = try_load(s, w, AREA)?;
    let p = find(&mut l, id)?.clone();
    let q = q.trim();
    if p.state != Rollout::Draft
        || !current(&p, s, w)
        || !q.to_lowercase().contains(&p.trigger)
        || q.len() > 384
    {
        return Err("Invalid or superseded experiment".into());
    }
    let hash = digest(&q.to_lowercase());
    if holdout && (p.training.as_ref().is_none_or(|m| !m.candidate_hit) || p.training_hash == hash)
    {
        return Err("Pass the training case and use a different holdout question".into());
    }
    let (baseline_hit, baseline_bytes, baseline_us) = measure(s, w, &p, q, &p.target);
    // Evaluate the patch against a detached copy of the source snapshot. The
    // old rule for the same trigger is shadowed just as it would be on activation.
    let mut isolated = s.clone();
    l.patches
        .retain(|old| old.notebook != p.notebook || !q.to_lowercase().contains(&old.trigger));
    save(&mut isolated, w, AREA, &l)?;
    let expanded = format!("{q} {}", p.expand);
    let (candidate_hit, candidate_bytes, candidate_us) =
        measure(&isolated, w, &p, &expanded, &p.target);
    let m = Measurement {
        baseline_hit,
        candidate_hit,
        baseline_bytes,
        candidate_bytes,
        baseline_us,
        candidate_us,
        candidate_digest: p.id,
        source: p.target,
    };
    change(s, w, |l| {
        let patch = find(l, id)?;
        if holdout {
            patch.holdout = Some(m.clone());
            if m.candidate_hit {
                patch.state = Rollout::Tested
            }
        } else {
            patch.training_hash = hash;
            patch.training = Some(m.clone());
            patch.holdout = None;
        }
        Ok(m)
    })
}
pub fn approve(s: &mut WorkspaceSnapshot, w: u64, id: &str, percent: u8) -> Outcome<()> {
    owner(s, w)?;
    let mut l: Ledger = try_load(s, w, AREA)?;
    let p = find(&mut l, id)?;
    if !current(p, s, w)
        || percent == 0
        || !matches!(
            (&p.state, percent),
            (Rollout::Tested, 1..=25) | (Rollout::Canary, 100)
        )
        || p.training.as_ref().is_none_or(|r| !r.candidate_hit)
        || p.holdout.as_ref().is_none_or(|r| !r.candidate_hit)
    {
        return Err("Recheck source and complete both evaluations first".into());
    }
    if percent == 100 && (p.attempts < 3 || p.misses > 0) {
        return Err("Collect at least three successful trial observations".into());
    }
    p.percent = percent;
    p.state = if percent == 100 {
        Rollout::Live
    } else {
        Rollout::Canary
    };
    p.approved_by = Some(s.user.id);
    p.approved_at = now();
    p.last_change = format!("{} · {}%", now(), percent);
    save(s, w, AREA, &l)
}

pub(super) fn retire(l: &mut Ledger, id: &str, reason: &str) -> Outcome<()> {
    let p = find(l, id)?;
    if p.state == Rollout::Reverted {
        return Err("Already reverted".into());
    }
    p.state = Rollout::Reverted;
    p.percent = 0;
    p.last_change = scrub(reason);
    let target = p.target.clone();
    for lesson in &mut l.lessons {
        if lesson.refs.contains(&target) && lesson.stage == Stage::Enabled {
            lesson.stage = Stage::Retired;
            lesson
                .history
                .push(format!("{} · {}", now(), scrub(reason)));
        }
    }
    l.notices.push(format!(
        "{} · {} · {}",
        now(),
        id.chars().take(10).collect::<String>(),
        scrub(reason)
    ));
    Ok(())
}
pub fn rollback(s: &mut WorkspaceSnapshot, w: u64, id: &str, reason: &str) -> Outcome<()> {
    if reason.trim().is_empty() {
        return Err("Add a reason".into());
    }
    change(s, w, |l| retire(l, id, reason))
}
/// Non-enrolled questions do not influence the rollout. A missing expected
/// citation in two enrolled calls stops the rule; a revoked source stops it immediately.
pub fn observe(
    s: &mut WorkspaceSnapshot,
    w: u64,
    book: &str,
    q: &str,
    hits: &[Evidence],
) -> Outcome<()> {
    if owner(s, w).is_err() {
        return Ok(());
    }
    let mut l: Ledger = try_load(s, w, AREA)?;
    let Some(p) = l.patches.iter_mut().rev().find(|p| {
        p.notebook == book && matches!(p.state, Rollout::Canary | Rollout::Live) && cohort(p, q)
    }) else {
        return Ok(());
    };
    let id = p.id.clone();
    if !released(p, s, w) {
        retire(&mut l, &id, "Source or permission changed")?;
    } else {
        p.attempts = p.attempts.saturating_add(1);
        if !hits.iter().any(|e| quality::revision(e) == p.target) {
            p.misses = p.misses.saturating_add(1)
        }
        if p.misses >= 2 {
            retire(&mut l, &id, "Two missing citations")?
        }
    }
    save(s, w, AREA, &l)
}
