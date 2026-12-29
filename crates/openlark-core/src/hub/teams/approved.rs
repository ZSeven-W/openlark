//! Only reconstitute the exact Client projection, never flatten native objects.
//! A missing receipt, manual change, hidden data or an unverifiable reference
//! falls back to an aggregate. The native payload is used only for equality.
use super::*;
use crate::hub::{
    self, notebooks,
    studio::{self, Audience, Draft, Edition, Target},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewDraft {
    pub version: u64,
    pub author: String,
    pub text: String,
    #[serde(default)]
    pub writable: bool,
    pub key: String,
}

type Copies = BTreeMap<String, ReviewDraft>;
const AREA: &str = "teamdrafts";

fn approved(s: &WorkspaceSnapshot, d: &DocMeta) -> Option<(String, String)> {
    let w = d.workspace_id;
    let editions: Vec<Edition> = hub::try_load(s, w, "studio").ok()?;
    let mut candidates = editions.iter().filter(|e| e.doc_id == d.id);
    let edition = candidates.next()?;
    if candidates.next().is_some()
        || edition.audience != Audience::Client
        || edition.title != d.title
        || !studio::can_share(s, w, d.id)
        || !matches!(
            edition.target,
            Target::Sheet | Target::Board | Target::Slides
        )
        || edition.target.kind() != d.kind
    {
        return None;
    }
    let evidence = edition
        .sources
        .iter()
        .map(|(id, rev)| {
            notebooks::latest(s, w, &edition.notebook, id).filter(|e| &e.revision == rev)
        })
        .collect::<Option<Vec<_>>>()?;
    for en in [false, true] {
        let draft = Draft::build(
            s,
            w,
            &edition.notebook,
            &evidence,
            edition.kind,
            Audience::Client,
            en,
        );
        if draft.parts.len() != evidence.len() {
            return None;
        }
        let projection = draft
            .project(s, |e| notebooks::verify(s, w, &edition.notebook, e))
            .ok()?;
        if projection.fingerprint() != edition.fingerprint {
            continue;
        }
        // Run the same native generator as Studio on a disposable source-only view.
        let mut minimal = crate::hosted::workspace(None, String::new(), String::new());
        minimal.workspaces = vec![s.workspaces.iter().find(|a| a.id == w)?.clone()];
        let ids = evidence
            .iter()
            .filter_map(|e| (e.doc_id != 0).then_some(e.doc_id))
            .collect::<BTreeSet<_>>();
        minimal.docs = s
            .docs
            .iter()
            .filter(|m| ids.contains(&m.id) && m.workspace_id == w)
            .cloned()
            .collect();
        minimal.doc_contents = s
            .doc_contents
            .iter()
            .filter(|c| ids.contains(&c.doc_id))
            .cloned()
            .collect();
        let generated = draft
            .commit(
                &mut minimal,
                &edition.fingerprint,
                edition.target,
                |_, e| notebooks::verify(s, w, &edition.notebook, e),
            )
            .ok()?;
        macro_rules! matches_source {
            ($field:ident) => {{
                let expected = minimal.$field.iter_mut().find(|v| v.doc_id == generated)?;
                expected.doc_id = d.id;
                s.$field.iter().find(|v| v.doc_id == d.id)? == expected
            }};
        }
        let unchanged = match edition.target {
            Target::Sheet => matches_source!(sheets),
            Target::Board => matches_source!(boards),
            Target::Slides => matches_source!(slides),
            _ => false,
        };
        if !unchanged {
            return None;
        }
        // Index and comparison headers sometimes reference private source
        // titles. Only forward verified, per-source body text, never headers,
        // locators, generated indexes or citation strings.
        let body = draft
            .parts
            .iter()
            .map(|part| part.text())
            .collect::<Vec<_>>()
            .join("\n");
        return valid_text(&body).then(|| (edition.fingerprint.clone(), body));
    }
    None
}

fn valid_text(body: &str) -> bool {
    !body.trim().is_empty() && body.len() <= 32768 && studio::safe_display(body)
}

pub(super) fn current(
    s: &WorkspaceSnapshot,
    d: &DocMeta,
    grant: &FolderGrant,
    binding: &str,
) -> Option<(String, ReviewDraft)> {
    if !grant.role.can_comment() {
        return None;
    }
    let (fingerprint, source) = approved(s, d)?;
    let key = hub::digest(&format!("{binding}/{fingerprint}"));
    let mut saved: Copies = hub::try_load(s, d.workspace_id, AREA).ok()?;
    let mut copy = saved.remove(&key).unwrap_or_else(|| ReviewDraft {
        version: 0,
        author: String::new(),
        text: source.clone(),
        writable: false,
        key: key.clone(),
    });
    if copy.key != key || !valid_text(&copy.text) || copy.author.len() > 64 {
        return None;
    }
    copy.writable = grant.role.can_edit();
    Some((source, copy))
}

pub(super) fn propose(
    s: &mut WorkspaceSnapshot,
    m: &Membership,
    actor: &str,
    p: Preview,
    review: &str,
    body: &str,
) -> Result<u64> {
    let mut copy = p.draft.ok_or(Error::Forbidden)?;
    if !copy.writable {
        return Err(Error::Forbidden);
    }
    if p.review != review || body.trim() == copy.text.trim() {
        return Err(Error::Conflict);
    }
    if !valid_text(body) {
        return Err(Error::Invalid);
    }
    let mut saved: Copies = hub::try_load(s, m.workspace, AREA).map_err(|_| Error::Invalid)?;
    if saved.len() >= 256 && !saved.contains_key(&copy.key) {
        return Err(Error::TooLarge);
    }
    copy.version = copy.version.checked_add(1).ok_or(Error::Conflict)?;
    copy.author = format!(
        "Reviewer · {}",
        &hub::digest(&format!("{}/{actor}", copy.key))[..12]
    );
    copy.text = body.trim().to_owned();
    copy.writable = false;
    saved.insert(copy.key.clone(), copy);
    hub::save(s, m.workspace, AREA, &saved).map_err(|_| Error::Invalid)?;
    Ok(p.doc)
}

impl Membership {
    /// Owner inspects only locally synced proposals, bound to a live projection.
    pub fn returned(&self, actor: &str, s: &WorkspaceSnapshot, now: i64) -> Vec<Preview> {
        if actor != self.owner
            || !s
                .projects
                .contains_key(&format!("hub:{}:{AREA}", self.workspace))
        {
            return vec![];
        }
        let Ok(entries) = self.browse(&self.member, s, now, "") else {
            return vec![];
        };
        entries
            .into_iter()
            .filter(|d| matches!(d.kind.as_str(), "sheet" | "board" | "slides"))
            .filter_map(|d| self.preview(&self.member, s, now, d.id).ok())
            .filter(|p| p.draft.as_ref().is_some_and(|c| c.version > 0))
            .take(20)
            .collect()
    }
}
