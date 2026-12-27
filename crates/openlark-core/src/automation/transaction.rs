use super::*;
use crate::{SlideDeck, SlideElement, SlidePage};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug)]
pub struct Receipt {
    pub scope: Scope,
    pub created: Vec<u64>,
    hashes: Vec<[u8; 32]>,
    revert: Vec<(Source, String)>,
}

fn signature(s: &WorkspaceSnapshot, id: u64) -> Result<[u8; 32]> {
    let doc = s.docs.iter().find(|d| d.id == id).ok_or(STALE)?;
    let row = s.doc_contents.iter().find(|d| d.doc_id == id);
    let base = s.bases.iter().find(|d| d.doc_id == id);
    let slides = s.slides.iter().find(|d| d.doc_id == id);
    let bytes = serde_json::to_vec(&(doc, row, base, slides)).map_err(|_| STALE)?;
    Ok(Sha256::digest(bytes).into())
}

fn replace(s: &mut WorkspaceSnapshot, src: &Source, after: &str) -> Result<()> {
    let id = src.anchor.doc;
    match &src.anchor.location {
        Location::Line(i) => {
            let doc = s
                .doc_contents
                .iter_mut()
                .find(|d| d.doc_id == id)
                .ok_or(STALE)?;
            if doc.markdown.lines().nth(*i) != Some(&src.text) {
                return Err(STALE.into());
            }
            update_line(doc, *i, after)?;
        }
        Location::Cell { sheet, a1 } => {
            let book = s.sheets.iter_mut().find(|d| d.doc_id == id).ok_or(STALE)?;
            let page = book
                .sheets
                .iter_mut()
                .find(|p| p.id == *sheet)
                .ok_or(STALE)?;
            let cell = page.cells.iter_mut().find(|c| c.a1 == *a1).ok_or(STALE)?;
            if cell.raw != src.text || after.trim().starts_with('=') {
                return Err(STALE.into());
            }
            cell.raw = after.into();
            crate::formula::recalculate_worksheet(page);
            book.revision = book.revision.saturating_add(1);
        }
        Location::Task(row_id) => {
            let base = s.bases.iter_mut().find(|d| d.doc_id == id).ok_or(STALE)?;
            let row = base
                .records
                .iter_mut()
                .find(|r| r.id == *row_id)
                .ok_or(STALE)?;
            let old = &row.due_date;
            let Some(prefix) = src.text.strip_suffix(old.as_str()) else {
                return Err(STALE.into());
            };
            let due = after.strip_prefix(prefix).ok_or(STALE)?;
            date(due)?;
            row.due_date = due.into();
            base.revision = base.revision.saturating_add(1);
        }
        Location::Slide(page_id) => {
            let deck = s.slides.iter_mut().find(|d| d.doc_id == id).ok_or(STALE)?;
            let page = deck
                .pages
                .iter_mut()
                .find(|p| p.id == *page_id)
                .ok_or(STALE)?;
            let mut parts = after.split('\n');
            page.title = parts.next().ok_or(STALE)?.into();
            let bullets = parts.map(str::to_string).collect::<Vec<_>>();
            if bullets.len() != page.bullets.len() {
                return Err("请在幻灯片内编辑复合段落 / Ambiguous slide text".into());
            }
            page.bullets = bullets;
            deck.revision = deck.revision.saturating_add(1);
        }
    }
    Ok(())
}

pub fn formula_preview(s: &WorkspaceSnapshot, proposal: &Proposal) -> Result<Vec<String>> {
    proposal.verify(s)?;
    let mut changes = vec![];
    // Preview only touched tabs and recalculate once for each whole batch.
    let mut by_sheet: BTreeMap<(u64, u64), Vec<(&str, &str)>> = BTreeMap::new();
    for edit in proposal.edits.iter().filter(|e| e.accepted) {
        let source = proposal.sources.get(edit.source).ok_or(STALE)?;
        if let Location::Cell { sheet, a1 } = &source.anchor.location {
            by_sheet
                .entry((source.anchor.doc, *sheet))
                .or_default()
                .push((a1.as_str(), &edit.after));
        }
    }
    for ((id, sheet), edits) in by_sheet {
        let book = s.sheets.iter().find(|b| b.doc_id == id).ok_or(STALE)?;
        let old = book
            .sheets
            .iter()
            .find(|tab| tab.id == sheet)
            .ok_or(STALE)?;
        let mut after = old.clone();
        for (a1, raw) in edits {
            let cell = after.cells.iter_mut().find(|c| c.a1 == a1).ok_or(STALE)?;
            cell.raw = raw.to_string();
        }
        crate::formula::recalculate_worksheet(&mut after);
        for (before, cell) in old.cells.iter().zip(&after.cells) {
            if cell.raw.starts_with('=') && before.computed != cell.computed {
                changes.push(format!(
                    "{} · {}!{}   {} → {}",
                    book.title, after.title, cell.a1, before.computed, cell.computed
                ));
            }
        }
    }
    Ok(changes)
}

fn cite(src: &Source) -> String {
    let label = short(&src.cite().replace(['[', ']', '\n', '\r'], " "), 130);
    format!("[{label}](/doc/{})", src.anchor.doc)
}

pub(crate) fn slide_page(id: u64, title: &str, bullets: Vec<String>) -> SlidePage {
    SlidePage {
        id,
        title: short(title, 80),
        subtitle: String::new(),
        bullets,
        accent_hex: "#3369D9".into(),
        notes: String::new(),
        elements: vec![],
    }
}

/// Only user-approved rows participate in the chart. Convert genuine quantities
/// to bars when available; otherwise show the accepted deliverable counts.
fn bars(proposal: &Proposal) -> Vec<(String, u32)> {
    let mut quantities = Vec::new();
    let mut sources = proposal.sources.clone();
    for (i, source) in sources.iter_mut().enumerate() {
        source.text = proposal.edited(i).to_owned()
    }
    for fact in facts(&sources) {
        if !proposal
            .cards
            .iter()
            .any(|row| row.accepted && row.source == fact.index)
        {
            continue;
        }
        if let Ok(amount) = fact.text.replace([',', '人', '元'], "").parse::<u32>() {
            quantities.push((short(&fact.label, 20), amount));
        }
    }
    if !quantities.is_empty() {
        quantities.truncate(6);
        return quantities;
    }
    [
        (Kind::Task, "任务", "Tasks"),
        (Kind::Risk, "风险", "Risks"),
        (Kind::Brief, "简报", "Brief"),
    ]
    .into_iter()
    .map(|(k, zh, en)| {
        let n = proposal
            .cards
            .iter()
            .filter(|r| r.accepted && r.kind == k)
            .count() as u32;
        (if proposal.en { en } else { zh }.to_string(), n)
    })
    .collect()
}

fn drafts(s: &mut WorkspaceSnapshot, p: &Proposal) -> Vec<u64> {
    let mut ids = vec![];
    let scope = p.scope;
    let text = |zh: &'static str, en: &'static str| if p.en { en } else { zh };
    let name = scope.label(s);
    for (kind, title) in [
        (Kind::Brief, text("项目简报", "Project brief")),
        (Kind::Risk, text("风险清单", "Risks")),
        (Kind::Task, text("执行任务", "Tasks")),
        (Kind::Slide, text("汇报稿", "Presentation")),
    ] {
        let accepted = p
            .cards
            .iter()
            .filter(|c| c.accepted && c.kind == kind)
            .collect::<Vec<_>>();
        if accepted.is_empty() {
            continue;
        }
        let full = format!("{} · {}", name, title);
        let id = match kind {
            Kind::Brief | Kind::Risk => {
                let mut body = format!("# {full}\n\n");
                for row in accepted {
                    body.push_str(&format!(
                        "- {}　{}\n",
                        row.text,
                        cite(&p.sources[row.source])
                    ));
                }
                note(s, scope, &full, &body)
            }
            Kind::Task => {
                let id = new_board(s, scope, &full);
                let b = s.bases.last_mut().expect("created task board");
                for (index, row) in accepted.iter().enumerate() {
                    let mut item = record(&row.text, index as u64 + 1, &row.owner, &row.due);
                    item.module_tag = p.sources[row.source].cite();
                    b.records.push(item);
                }
                id
            }
            Kind::Slide => {
                let id = item(s, scope, &full, "slides");
                let mut pages = accepted
                    .chunks(4)
                    .enumerate()
                    .map(|(index, group)| {
                        let mut page = slide_page(
                            index as u64 + 1,
                            &full,
                            group.iter().map(|c| c.text.clone()).collect(),
                        );
                        page.notes = group
                            .iter()
                            .map(|c| p.sources[c.source].cite())
                            .collect::<Vec<_>>()
                            .join("\n");
                        page
                    })
                    .collect::<Vec<_>>();
                let chart_title = text("项目指标", "Project metrics");
                let mut chart = slide_page(pages.len() as u64 + 1, chart_title, Vec::new());
                chart.elements.push(SlideElement {
                    id: 1,
                    kind: "chart".into(),
                    title: chart_title.into(),
                    body: String::new(),
                    accent_hex: "#3369D9".into(),
                    x: 96,
                    y: 132,
                    w: 650,
                    h: 310,
                    rows: vec![],
                    bars: bars(p),
                });
                pages.push(chart);
                s.slides.push(SlideDeck {
                    doc_id: id,
                    title: full,
                    revision: 1,
                    pages,
                });
                id
            }
        };
        ids.push(id);
    }
    ids
}

impl Proposal {
    pub fn apply(&self, s: &mut WorkspaceSnapshot) -> Result<Receipt> {
        self.verify(s)?;
        if !self.resolved() {
            return Err("请先选择冲突项的权威出处 / Choose the authoritative source first".into());
        }
        if self
            .cards
            .iter()
            .any(|item| item.source >= self.sources.len())
            || self
                .edits
                .iter()
                .any(|item| item.source >= self.sources.len())
        {
            return Err(STALE.into());
        }
        let mut next = s.clone();
        for e in self.edits.iter().filter(|e| e.accepted) {
            replace(&mut next, &self.sources[e.source], &e.after)?;
        }
        let created = drafts(&mut next, self);
        let hashes = created
            .iter()
            .map(|id| signature(&next, *id))
            .collect::<Result<Vec<_>>>()?;
        let mut revert = vec![];
        for e in self.edits.iter().filter(|e| e.accepted) {
            let source = &self.sources[e.source];
            let current = source_at(&next, self.scope, &source.anchor).ok_or(STALE)?;
            revert.push((current, source.text.clone()));
        }
        if created.is_empty() && revert.is_empty() {
            return Err("请勾选要采纳的内容 / Select changes to apply".into());
        }
        *s = next;
        Ok(Receipt {
            scope: self.scope,
            created,
            hashes,
            revert,
        })
    }
}

impl Receipt {
    /// Do not retain old document text in the synced project ledger.
    /// Consume the session-local receipt once; preserve independently edited drafts.
    pub fn undo(&self, s: &mut WorkspaceSnapshot) -> Result<(usize, usize)> {
        let mut next = s.clone();
        let mut applied = 0;
        let mut skipped = 0;
        for (expected, before) in &self.revert {
            let Some(now) = source_at(&next, self.scope, &expected.anchor) else {
                skipped += 1;
                continue;
            };
            if now.text != expected.text
                || now.heading != expected.heading
                || now.title != expected.title
            {
                skipped += 1;
                continue;
            }
            replace(&mut next, &now, before)?;
            applied += 1;
        }
        for (&id, hash) in self.created.iter().zip(&self.hashes) {
            if self.scope.contains(s, id)
                && signature(s, id).ok().as_ref() == Some(hash)
                && !crate::references::has_dependents(s, id)
            {
                if let Some(doc) = next.docs.iter_mut().find(|d| d.id == id) {
                    doc.trashed = true;
                    doc.deleted_at = Some(project::today());
                }
                applied += 1;
            } else {
                skipped += 1
            }
        }
        *s = next;
        Ok((applied, skipped))
    }
}
