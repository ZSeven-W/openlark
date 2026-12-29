//! A save always creates a distinct native item. No update to an earlier
//! report, or to a guest-approved edition, is performed implicitly.
use super::*;
use crate::{
    hub, project, BaseRecord, BaseStatus, BaseTable, BoardEdge, BoardNode, DocContent, SheetCell,
    SheetWorkbook, SlideDeck, SlidePage, WhiteboardDoc, Worksheet,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Document,
    Sheet,
    Board,
    Slides,
    Tasks,
    Delivery,
}
impl Target {
    pub fn kind(self) -> &'static str {
        match self {
            Self::Document | Self::Delivery => "doc",
            Self::Sheet => "sheet",
            Self::Board => "board",
            Self::Slides => "slides",
            Self::Tasks => "base",
        }
    }
}

/// A receipt never stores a second copy of source text or file payloads.
/// Every save records the exact versions of all included references.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edition {
    pub doc_id: u64,
    pub title: String,
    pub sources: Vec<(String, String)>,
    pub notebook: String,
    pub frozen: bool,
    pub created: i64,
    pub audience: Audience,
    pub kind: Kind,
    pub fingerprint: String,
    pub target: Target,
    pub body_hash: Option<String>,
}

pub fn history(s: &WorkspaceSnapshot, workspace: u64) -> Vec<Edition> {
    let mut reports: Vec<Edition> = hub::load(s, workspace, "studio");
    reports.retain(|r| automation::Scope::root(workspace).contains(s, r.doc_id));
    reports
}

fn literal(text: &str) -> String {
    if text
        .trim_start()
        .starts_with(['=', '+', '-', '@', '\t', '\r'])
    {
        format!("'{text}")
    } else {
        text.to_owned()
    }
}

fn sheet(p: &Projection, id: u64, en: bool) -> SheetWorkbook {
    let mut cells = vec![];
    let headings = if en {
        ["Topic", "Detail", "Source"]
    } else {
        ["主题", "内容", "出处"]
    };
    let content = std::iter::once(headings).chain(
        p.rows
            .iter()
            .map(|r| [r.heading.as_str(), r.text.as_str(), r.citation.as_str()]),
    );
    for (row, line) in content.enumerate() {
        for (col, val) in line.iter().enumerate() {
            let value = literal(val);
            cells.push(SheetCell {
                a1: format!("{}{}", crate::col_index_to_letters(col), row + 1),
                row,
                col,
                raw: value.clone(),
                computed: value,
            })
        }
    }
    SheetWorkbook {
        doc_id: id,
        title: p.title.clone(),
        revision: 1,
        sheets: vec![Worksheet {
            id: 1,
            title: p.title.clone(),
            rows: p.rows.len() + 1,
            cols: 3,
            cells,
        }],
    }
}

fn board(p: &Projection, id: u64) -> WhiteboardDoc {
    let mut nodes = vec![BoardNode {
        id: "root".into(),
        label: p.title.clone(),
        x: 18.,
        y: 18.,
        w: 315.,
        h: 70.,
        kind: "box".into(),
        color_hex: "#1456F0".into(),
    }];
    let mut edges = vec![];
    let mut floor = [120f32; 3];
    for (i, r) in p.rows.iter().enumerate() {
        let col = i % 3;
        let key = format!("source-{i}");
        let label = format!("{}\n{}\n{}", r.heading, r.text, r.citation);
        let h = 48.
            + label
                .lines()
                .map(|line| line.chars().count().div_ceil(17).max(1))
                .sum::<usize>() as f32
                * 20.;
        nodes.push(BoardNode {
            id: key.clone(),
            label,
            x: 18. + 350. * col as f32,
            y: floor[col],
            w: 315.,
            h,
            kind: "box".into(),
            color_hex: ["#1456F0", "#00A67D", "#7859D8"][col].into(),
        });
        floor[col] += h + 26.;
        edges.push(BoardEdge {
            from: "root".into(),
            to: key,
            label: (i + 1).to_string(),
        });
    }
    WhiteboardDoc {
        doc_id: id,
        title: p.title.clone(),
        revision: 1,
        nodes,
        edges,
    }
}

fn slides(p: &Projection, id: u64) -> SlideDeck {
    let mut pages = vec![];
    for r in &p.rows {
        for fragment in super::export::chunks(&r.text, 280) {
            pages.push(SlidePage {
                id: pages.len() as u64 + 1,
                title: r.heading.clone(),
                subtitle: r.citation.clone(),
                bullets: vec![fragment],
                accent_hex: "#1456F0".into(),
                notes: String::new(),
                elements: vec![],
            });
        }
    }
    SlideDeck {
        doc_id: id,
        title: p.title.clone(),
        revision: 1,
        pages,
    }
}

fn tasks(p: &Projection, id: u64, mut serial: u64) -> BaseTable {
    let mut records = vec![];
    for item in &p.rows {
        let owner = super::analysis::person(&item.text)
            .unwrap_or_default()
            .to_owned();
        records.push(BaseRecord {
            id: serial,
            title: format!("{} · {}", item.text, item.citation),
            owner,
            status: BaseStatus::Todo,
            priority: String::new(),
            estimate_days: 0,
            progress: 0,
            due_date: automation::mentioned_date(&item.text).unwrap_or_default(),
            done: false,
            module_tag: p.title.clone(),
        });
        serial += 1;
    }
    BaseTable {
        doc_id: id,
        name: p.title.clone(),
        revision: 1,
        records,
    }
}

impl Draft {
    /// Callers must resolve each citation from live workspace/index data in
    /// the supplied verifier. The preview digest binds edits and target text.
    pub fn commit(
        &self,
        s: &mut WorkspaceSnapshot,
        approved: &str,
        target: Target,
        mut verify: impl FnMut(&WorkspaceSnapshot, &Evidence) -> bool,
    ) -> Result<u64> {
        let projection = self.project(s, |e| verify(s, e))?;
        if projection.fingerprint() != approved {
            return Err("预览已变化，请重新核对 / Preview changed".into());
        }
        if target == Target::Delivery && self.audience != Audience::Client {
            return Err("仅客户版可交付 / Client version required".into());
        }
        let location = s
            .workspaces
            .iter()
            .find(|w| w.id == self.workspace)
            .ok_or("Missing workspace")?
            .name
            .clone();
        let mut receipts: Vec<Edition> = hub::try_load(s, self.workspace, "studio")?;
        let doc_id = project::next_id(s);
        let frozen = target == Target::Delivery;
        let title = format!("{} · {} · {}", projection.title, project::today(), doc_id);
        let row_id = s
            .bases
            .iter()
            .flat_map(|b| b.records.iter().map(|r| r.id))
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .filter(|n| n.saturating_add(projection.rows.len() as u64) < 9_007_199_254_740_992);
        if target == Target::Tasks && row_id.is_none() {
            return Err("Task ID limit".into());
        }
        receipts.push(Edition {
            doc_id,
            title: title.clone(),
            sources: self
                .parts
                .iter()
                .map(|p| (p.source.id.clone(), p.source.revision.clone()))
                .collect(),
            notebook: self.notebook.clone(),
            frozen,
            created: hub::now(),
            audience: self.audience,
            kind: self.kind,
            fingerprint: approved.into(),
            target,
            body_hash: frozen.then(|| hub::digest(&projection.markdown())),
        });
        hub::save(s, self.workspace, "studio", &receipts)?;
        let id = project::add_item(s, None, &title, target.kind());
        debug_assert_eq!(id, doc_id);
        if let Some(meta) = s.docs.last_mut() {
            meta.workspace_id = self.workspace;
            meta.location = location;
        }
        match target {
            Target::Document | Target::Delivery => s.doc_contents.push(DocContent {
                doc_id,
                markdown: projection.markdown(),
                revision: 1,
                comments: vec![],
                callout: None,
            }),
            Target::Sheet => s.sheets.push(sheet(&projection, doc_id, self.en)),
            Target::Board => s.boards.push(board(&projection, doc_id)),
            Target::Slides => s.slides.push(slides(&projection, doc_id)),
            Target::Tasks => s
                .bases
                .push(tasks(&projection, doc_id, row_id.unwrap_or(1))),
        }
        Ok(doc_id)
    }
}

/// Check the live sources when a Studio material is explicitly handed to
/// delivery. Already published copies are immutable and use their own ACL.
pub fn can_share(s: &WorkspaceSnapshot, workspace: u64, id: u64) -> bool {
    let Ok(receipts) = hub::try_load::<Vec<Edition>>(s, workspace, "studio") else {
        return false;
    };
    let Some(r) = receipts.iter().find(|r| r.doc_id == id) else {
        return true;
    };
    if r.audience != Audience::Client || r.sources.is_empty() || r.sources.len() > MAX_REFERENCES {
        return false;
    }
    if r.frozen
        && !s
            .doc_contents
            .iter()
            .any(|c| c.doc_id == id && Some(hub::digest(&c.markdown)) == r.body_hash)
    {
        return false;
    }
    r.sources.iter().all(|(key, rev)| {
        hub::notebooks::latest(s, workspace, &r.notebook, key).is_some_and(|e| {
            e.revision == *rev
                && permits(Audience::Client, &e)
                && displayable(s, &e, Audience::Client)
        })
    })
}
