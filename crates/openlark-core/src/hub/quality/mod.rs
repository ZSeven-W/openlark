//! Feedback is scoped to an immutable source revision. Never store a prompt,
//! source text, model credentials or filesystem path in the activity history.
use super::{digest, load, now, save, try_load, Evidence};
use crate::WorkspaceSnapshot;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub mod benchmark;
pub type Revision = (String, String);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct History {
    pub events: Vec<Event>,
    pub ratings: BTreeMap<String, Review>,
    pub report: Option<benchmark::Report>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Event {
    pub question_hash: String,
    pub notebook: String,
    pub at: i64,
    pub latency_ms: u64,
    pub bytes: usize,
    pub refs: Vec<Revision>,
    pub accepted: bool,
    /// Human review is separate from a successful locator lookup or a helpful vote.
    #[serde(default)]
    pub supported: Option<bool>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rating {
    Wrong,
    Outdated,
    Withdrawn,
    Useful,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Review {
    pub key: Revision,
    pub at: i64,
    pub status: Rating,
    pub reviewed: bool,
    pub actor: u64,
    pub doc_id: u64,
}
const KEY: &str = "quality";
pub fn history(s: &WorkspaceSnapshot, w: u64) -> History {
    load(s, w, KEY)
}
pub fn revision(e: &Evidence) -> Revision {
    (e.id.clone(), e.revision.clone())
}
pub fn muted(s: &WorkspaceSnapshot, w: u64) -> BTreeSet<Revision> {
    history(s, w)
        .ratings
        .into_values()
        .filter(|r| r.status == Rating::Withdrawn)
        .map(|r| r.key)
        .collect()
}
pub fn record(
    s: &mut WorkspaceSnapshot,
    w: u64,
    book: &str,
    question: &str,
    hits: &[Evidence],
    latency_ms: u64,
) {
    let Ok(mut h) = try_load::<History>(s, w, KEY) else {
        return;
    };
    h.events.insert(
        0,
        Event {
            question_hash: digest(question),
            notebook: book.into(),
            at: now(),
            latency_ms,
            bytes: hits.iter().map(|e| e.snippet.len()).sum(),
            refs: hits.iter().take(12).map(revision).collect(),
            accepted: false,
            supported: None,
        },
    );
    h.events.truncate(128);
    let _ = save(s, w, KEY, &h);
    let _ = super::evolution::observe(s, w, book, question, hits);
}
pub fn check_support(
    s: &mut WorkspaceSnapshot,
    w: u64,
    book: &str,
    question: &str,
    hits: &[Evidence],
    supported: bool,
) -> Result<(), String> {
    if hits.is_empty()
        || hits.len() > 12
        || hits
            .iter()
            .any(|e| !super::notebooks::verify(s, w, book, e))
    {
        return Err("Recheck the current evidence before reviewing".into());
    }
    let mut h = try_load::<History>(s, w, KEY)?;
    let fingerprint = digest(question.trim());
    let refs = hits.iter().map(revision).collect::<Vec<_>>();
    let event = h
        .events
        .iter_mut()
        .find(|event| {
            event.notebook == book && event.question_hash == fingerprint && event.refs == refs
        })
        .ok_or("No matching question and source revisions")?;
    event.supported = Some(supported);
    save(s, w, KEY, &h)
}

pub fn report(s: &mut WorkspaceSnapshot, w: u64, r: benchmark::Report) -> Result<(), String> {
    let mut h = try_load::<History>(s, w, KEY)?;
    h.report = Some(r);
    save(s, w, KEY, &h)
}

pub fn feedback(
    s: &mut WorkspaceSnapshot,
    w: u64,
    items: &[Evidence],
    status: Rating,
) -> Result<usize, String> {
    let mut h = try_load::<History>(s, w, KEY)?;
    if items.is_empty() || items.len() > 100 {
        return Err("Choose 1–100 sources".into());
    }
    let mut dependents = BTreeSet::new();
    for e in items {
        let key = revision(e);
        if e.id.is_empty() || e.revision.is_empty() {
            return Err("Missing source version".into());
        }
        let id = digest(&format!("{}|{}", e.id, e.revision));
        if let Some(old) = h.ratings.get(&id) {
            if old.status == Rating::Withdrawn {
                return Err("Already withdrawn".into());
            }
        }
        h.ratings.insert(
            id,
            Review {
                key: key.clone(),
                status,
                at: now(),
                reviewed: matches!(status, Rating::Useful | Rating::Withdrawn),
                actor: s.user.id,
                doc_id: e.doc_id,
            },
        );
        if h.ratings.len() > 4096 {
            return Err("Review queue full".into());
        }
        for (idx, event) in h.events.iter().enumerate() {
            if event.refs.contains(&key) {
                dependents.insert(idx);
            }
        }
        if status == Rating::Useful {
            if let Some(event) = h.events.iter_mut().find(|v| v.refs.contains(&key)) {
                event.accepted = true
            }
        }
    }
    if status == Rating::Withdrawn {
        let keys = items.iter().map(revision).collect();
        super::evolution::withdraw(s, w, &keys, "Withdrawn by reviewer")?;
    }
    save(s, w, KEY, &h)?;
    Ok(dependents.len())
}

pub fn resolve(s: &mut WorkspaceSnapshot, w: u64, id: &str, withdraw: bool) -> Result<(), String> {
    let mut h = try_load::<History>(s, w, KEY)?;
    let row = h.ratings.get_mut(id).ok_or("Review not found")?;
    if row.reviewed {
        return Err("Review already closed".into());
    }
    if !s
        .workspaces
        .iter()
        .any(|ws| ws.id == w && ws.owner_id == s.user.id)
    {
        return Err("Review requires the workspace owner".into());
    }
    row.reviewed = true;
    if withdraw {
        super::evolution::withdraw(
            s,
            w,
            &BTreeSet::from([row.key.clone()]),
            "Withdrawn after review",
        )?;
        row.status = Rating::Withdrawn
    }
    save(s, w, KEY, &h)
}

pub fn impact(s: &WorkspaceSnapshot, w: u64, e: &Evidence) -> Vec<u64> {
    let lib = super::notebooks::Library::read(s, w);
    let mut ids: BTreeSet<_> = lib
        .saved
        .iter()
        .filter(|n| {
            n.refs
                .iter()
                .any(|r| r.id == e.id && r.revision == e.revision)
        })
        .map(|n| n.doc_id)
        .collect();
    for c in &s.doc_contents {
        if !e.id.is_empty() && c.markdown.contains(&e.id) && c.markdown.contains(&e.revision) {
            ids.insert(c.doc_id);
        }
    }
    ids.extend(
        super::studio::history(s, w)
            .into_iter()
            .filter(|a| a.sources.contains(&revision(e)))
            .map(|a| a.doc_id),
    );
    ids.retain(|id| {
        s.docs
            .iter()
            .any(|d| d.id == *id && !d.trashed && d.workspace_id == w)
    });
    ids.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verifies_the_question_and_revisions_before_recording_human_support() {
        let mut s = crate::hosted::workspace(None, "Reviewer".into(), crate::project::today());
        crate::project::add_note(&mut s, None, "Review", "Redwood uses staged deployment");
        let hits = super::super::notebooks::recall(&s, 1, "", "Redwood", 4);
        assert!(!hits.is_empty());
        record(&mut s, 1, "", "Redwood", &hits, 15);
        assert!(check_support(&mut s, 1, "", "Elm", &hits, true).is_err());
        check_support(&mut s, 1, "", "Redwood", &hits, false).unwrap();
        let event = &history(&s, 1).events[0];
        assert!(!event.accepted);
        assert_eq!(event.supported, Some(false));
        s.doc_contents[0].revision += 1;
        assert!(check_support(&mut s, 1, "", "Redwood", &hits, true).is_err());
    }
    #[test]
    fn removes_only_the_reported_revision_and_never_records_the_prompt() {
        let mut s = crate::hosted::workspace(None, "User".into(), crate::project::today());
        let e = Evidence {
            id: "id".into(),
            revision: "v1".into(),
            snippet: "top secret".into(),
            ..Default::default()
        };
        record(&mut s, 1, "", "very private", std::slice::from_ref(&e), 31);
        assert_eq!(feedback(&mut s, 1, &[e], Rating::Wrong).unwrap(), 1);
        let h = history(&s, 1);
        let key = h.ratings.keys().next().unwrap();
        let owner = s.user.id;
        s.user.id = owner + 1;
        assert!(resolve(&mut s, 1, key, true).is_err());
        assert!(muted(&s, 1).is_empty());
        s.user.id = owner;
        resolve(&mut s, 1, key, true).unwrap();
        assert!(muted(&s, 1).contains(&("id".into(), "v1".into())));
        assert!(!muted(&s, 1).contains(&("id".into(), "v2".into())));
        let saved = serde_json::to_string(&s.projects).unwrap();
        assert!(!saved.contains("very private") && !saved.contains("top secret"));
    }
}
