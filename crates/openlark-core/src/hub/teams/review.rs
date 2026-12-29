//! The canonical object stays private. Discuss only a projection scoped to the
//! same owner, workspace, shared folder, object and revision. Never use a
//! review key as a credential: preview and append both require a live grant.
use super::*;
use crate::hub;

type Threads = BTreeMap<String, Vec<DocComment>>;
const AREA: &str = "teamreviews";

pub(super) fn label(d: &DocMeta) -> String {
    match d.kind.as_str() {
        "board" | "sheet" | "slides" | "base" => format!("{} #{}", d.kind, d.id),
        _ => d.title.chars().take(180).collect(),
    }
}

pub(super) fn role(grant: &FolderGrant) -> Role {
    if grant.role.can_comment() {
        Role::Comment
    } else {
        Role::Read
    }
}

fn summary(s: &WorkspaceSnapshot, d: &DocMeta) -> Result<(u64, String)> {
    // A summary deliberately excludes cell values, formulas, links, hidden
    // columns, member names, labels, slide notes and attachment references.
    macro_rules! object {
        ($items:expr) => {{
            let mut items = $items.iter().filter(|x| x.doc_id == d.id);
            let value = items.next().ok_or(Error::Invalid)?;
            if items.next().is_some() {
                return Err(Error::Invalid);
            }
            value
        }};
    }
    match d.kind.as_str() {
        "sheet" => {
            let sheet = object!(s.sheets);
            Ok((
                sheet.revision,
                format!("Worksheets · {}", sheet.sheets.len()),
            ))
        }
        "board" => {
            let board = object!(s.boards);
            Ok((
                board.revision,
                format!(
                    "Nodes · {} ／ Links · {}",
                    board.nodes.len(),
                    board.edges.len()
                ),
            ))
        }
        "slides" => {
            let deck = object!(s.slides);
            Ok((deck.revision, format!("Slides · {}", deck.pages.len())))
        }
        "base" => {
            let base = object!(s.bases);
            Ok((base.revision, format!("Records · {}", base.records.len())))
        }
        _ => Err(Error::Invalid),
    }
}

fn threads(s: &WorkspaceSnapshot, w: u64) -> Result<Threads> {
    hub::try_load(s, w, AREA).map_err(|_| Error::Invalid)
}

pub(super) fn preview(
    s: &WorkspaceSnapshot,
    d: &DocMeta,
    grant: &FolderGrant,
    m: &Membership,
) -> Result<Preview> {
    let (revision, text) = summary(s, d)?;
    let title = label(d);
    let binding = (
        &m.owner,
        m.workspace,
        grant.folder,
        d.id,
        &d.kind,
        &title,
        revision,
        &text,
    );
    let binding = hub::digest(&serde_json::to_string(&binding).map_err(|_| Error::Invalid)?);
    let (text, review, draft) =
        if let Some((source, copy)) = approved::current(s, d, grant, &binding) {
            let review = hub::digest(&format!("{}/{}/{}", copy.key, copy.version, copy.text));
            (source, review, Some(copy))
        } else {
            (text, binding, None)
        };
    let comments = if grant.role.can_comment() {
        threads(s, m.workspace)?.remove(&review).unwrap_or_default()
    } else {
        Vec::new()
    };
    if comments.len() > 64
        || comments
            .iter()
            .any(|c| c.body.len() > 2048 || c.author_name.len() > 64 || c.created_at.len() > 64)
    {
        return Err(Error::TooLarge);
    }
    Ok(Preview {
        doc: d.id,
        title,
        text,
        revision,
        comments,
        review,
        draft,
        role: role(grant),
        expires: grant.expires,
        // Discussions can contain peer feedback. Always reauthorize online.
        offline_until: 0,
    })
}

pub(super) fn append(
    s: &mut WorkspaceSnapshot,
    m: &Membership,
    review: &str,
    actor: &str,
    body: &str,
    now: i64,
) -> Result<()> {
    let mut data = threads(s, m.workspace)?;
    if body.len() > 2048 || (data.len() >= 1024 && !data.contains_key(review)) {
        return Err(Error::TooLarge);
    }
    let items = data.entry(review.to_owned()).or_default();
    if items.len() >= 64 {
        return Err(Error::TooLarge);
    }
    let id = items
        .iter()
        .map(|c| c.id)
        .max()
        .unwrap_or_default()
        .checked_add(1)
        .ok_or(Error::TooLarge)?;
    let author = hub::digest(&format!("{review}/{actor}"));
    items.push(DocComment {
        id,
        author_name: format!("Reviewer · {}", &author[..12]),
        body: body.trim().to_owned(),
        created_at: chrono::DateTime::from_timestamp(now, 0)
            .ok_or(Error::Invalid)?
            .to_rfc3339(),
    });
    hub::save(s, m.workspace, AREA, &data).map_err(|_| Error::Invalid)
}
