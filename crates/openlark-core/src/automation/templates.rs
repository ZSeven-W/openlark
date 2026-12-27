use super::*;
use crate::{SheetWorkbook, SlideDeck, WhiteboardDoc, Worksheet};

/// Store shape and relative dates only. Client names, text, row contents, cell
/// values, file paths and server permissions never become template data.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Template {
    pub label: String,
    parts: Vec<Part>,
    links: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Part {
    Note(Vec<usize>),
    Board(Vec<Slot>),
    Sheet(Vec<(usize, usize)>),
    Slides(usize),
    Canvas,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Slot {
    days: Option<i64>,
    duration: u8,
    reminder: u32,
    deps: Vec<(usize, usize)>,
    origin: Option<usize>,
}

impl Template {
    pub fn size(&self) -> usize {
        self.parts.len()
    }
}

pub fn save_template(
    s: &mut WorkspaceSnapshot,
    scope: Scope,
    ids: &[u64],
    label: &str,
    today: &str,
) -> Result<()> {
    let mut l = Ledger::read(s)?;
    let label = label.trim();
    let unique = ids.iter().collect::<BTreeSet<_>>();
    if label.is_empty()
        || label.chars().count() > 64
        || l.templates.iter().any(|t| t.label == label)
    {
        return Err("请输入未使用过的模板名 / Choose a new template name".into());
    }
    if ids.is_empty() || ids.len() > 100 || ids.len() != unique.len() || l.templates.len() >= 50 {
        return Err(
            "请选择 1–100 份材料，最多保存 50 个模板 / Choose 1–100 items, max 50 templates".into(),
        );
    }
    let day = date(today)?;
    let mut parts = vec![];
    for &id in ids {
        if !scope.contains(s, id) {
            return Err(ACCESS.into());
        }
        let part = if let Some(board) = s.bases.iter().find(|b| b.doc_id == id) {
            let mut slots = vec![];
            for r in &board.records {
                let t = l
                    .tracks
                    .get(&task_key(id, r.id))
                    .cloned()
                    .unwrap_or_default();
                slots.push(Slot {
                    days: date(&r.due_date).ok().map(|d| (d - day).num_days().max(0)),
                    duration: r.estimate_days,
                    reminder: t.reminder,
                    deps: t
                        .depends_on
                        .iter()
                        .filter_map(|dep| {
                            let (board, row) = parse_task(dep)?;
                            let a = ids.iter().position(|id| *id == board)?;
                            let b = s
                                .bases
                                .iter()
                                .find(|b| b.doc_id == board)?
                                .records
                                .iter()
                                .position(|r| r.id == row)?;
                            Some((a, b))
                        })
                        .collect(),
                    origin: t
                        .origin
                        .and_then(|a| ids.iter().position(|id| *id == a.doc)),
                });
            }
            Part::Board(slots)
        } else if let Some(w) = s.sheets.iter().find(|d| d.doc_id == id) {
            Part::Sheet(w.sheets.iter().map(|t| (t.rows, t.cols)).collect())
        } else if let Some(w) = s.slides.iter().find(|d| d.doc_id == id) {
            Part::Slides(w.pages.len())
        } else if s.boards.iter().any(|d| d.doc_id == id) {
            Part::Canvas
        } else if let Some(d) = s.doc_contents.iter().find(|d| d.doc_id == id) {
            Part::Note(
                d.markdown
                    .lines()
                    .filter_map(|line| {
                        let n = line.chars().take_while(|&c| c == '#').count();
                        (n > 0 && n <= 6 && line.as_bytes().get(n) == Some(&b' ')).then_some(n)
                    })
                    .take(100)
                    .collect(),
            )
        } else {
            return Err(ACCESS.into());
        };
        parts.push(part);
    }
    l.templates.push(Template {
        label: label.into(),
        parts,
        links: crate::references::template(s, ids),
    });
    l.save(s)
}

pub fn remove_template(s: &mut WorkspaceSnapshot, label: &str) -> Result<()> {
    let mut l = Ledger::read(s)?;
    l.templates.retain(|t| t.label != label);
    l.save(s)
}

pub fn use_template(
    s: &mut WorkspaceSnapshot,
    scope: Scope,
    label: &str,
    project_name: &str,
    start: &str,
) -> Result<Scope> {
    if !scope.valid(s) || project_name.trim().is_empty() || project_name.len() > 160 {
        return Err("请填写新项目名称 / Enter a new project name".into());
    }
    date(start)?;
    let mut next = s.clone();
    let mut l = Ledger::read(s)?;
    let t = l
        .templates
        .iter()
        .find(|t| t.label == label)
        .cloned()
        .ok_or(STALE)?;
    if t.parts.len() > 100 {
        return Err(STALE.into());
    }
    let folder = item(&mut next, scope, project_name, "folder");
    let target = Scope {
        workspace: scope.workspace,
        folder: Some(folder),
    };
    let mut ids = vec![];
    for (index, part) in t.parts.iter().enumerate() {
        let name = format!("{} · {:02}", project_name, index + 1);
        let id = match part {
            Part::Note(levels) => {
                let outline = levels
                    .iter()
                    .enumerate()
                    .map(|(j, n)| format!("{} {name} / {}", "#".repeat((*n).min(6)), j + 1))
                    .collect::<Vec<_>>()
                    .join("\n\n");
                note(&mut next, target, &name, &outline)
            }
            Part::Board(slots) => {
                if slots.len() > 10_000 {
                    return Err(STALE.into());
                }
                let id = new_board(&mut next, target, &name);
                for (j, slot) in slots.iter().enumerate() {
                    let due = slot
                        .days
                        .map(|days| date_add(start, days))
                        .transpose()?
                        .unwrap_or_default();
                    let name = format!("{} · Task {}", name, j + 1);
                    let mut r = record(&name, j as u64 + 1, "", &due);
                    r.estimate_days = slot.duration;
                    next.bases.last_mut().ok_or(STALE)?.records.push(r);
                }
                id
            }
            Part::Sheet(tabs) => {
                let id = item(&mut next, target, &name, "sheet");
                let sheets = tabs
                    .iter()
                    .enumerate()
                    .map(|(j, (r, c))| Worksheet {
                        id: j as u64 + 1,
                        title: format!("Sheet {}", j + 1),
                        rows: (*r).clamp(1, 1_048_576),
                        cols: (*c).clamp(1, 16384),
                        cells: vec![],
                    })
                    .collect();
                next.sheets.push(SheetWorkbook {
                    doc_id: id,
                    title: name,
                    revision: 1,
                    sheets,
                });
                id
            }
            Part::Slides(count) => {
                if *count > 1000 {
                    return Err(STALE.into());
                }
                let id = item(&mut next, target, &name, "slides");
                let pages = (1..=(*count).max(1))
                    .map(|k| slide_page(k as u64, &name, vec![]))
                    .collect();
                next.slides.push(SlideDeck {
                    doc_id: id,
                    title: name,
                    revision: 1,
                    pages,
                });
                id
            }
            Part::Canvas => {
                let id = item(&mut next, target, &name, "board");
                next.boards.push(WhiteboardDoc {
                    doc_id: id,
                    title: name,
                    revision: 1,
                    nodes: vec![],
                    edges: vec![],
                });
                id
            }
        };
        ids.push(id);
    }
    for (i, part) in t.parts.iter().enumerate() {
        let Part::Board(slots) = part else { continue };
        for (j, slot) in slots.iter().enumerate() {
            let mut track = Tracking {
                reminder: slot.reminder.min(365),
                ..Default::default()
            };
            for &(a, b) in &slot.deps {
                let Some(Part::Board(old)) = t.parts.get(a) else {
                    return Err(STALE.into());
                };
                if b >= old.len() {
                    return Err(STALE.into());
                }
                track.depends_on.insert(task_key(ids[a], b as u64 + 1));
            }
            if let Some(index) = slot.origin {
                let doc = *ids.get(index).ok_or(STALE)?;
                let source = next
                    .doc_contents
                    .iter_mut()
                    .find(|r| r.doc_id == doc)
                    .ok_or(STALE)?;
                let title = &next
                    .bases
                    .iter()
                    .find(|b| b.doc_id == ids[i])
                    .ok_or(STALE)?
                    .records[j]
                    .title;
                if !source.markdown.is_empty() && !source.markdown.ends_with('\n') {
                    source.markdown.push('\n');
                }
                let line = source.markdown.lines().count();
                source.markdown.push_str(&format!("- [ ] {title}\n"));
                track.origin = Some(Anchor {
                    doc,
                    location: Location::Line(line),
                });
                track.check_line = Some(line);
            }
            l.tracks.insert(task_key(ids[i], j as u64 + 1), track);
        }
    }
    crate::references::instantiate(&mut next, &t.links, &ids)?;
    l.save(&mut next)?;
    *s = next;
    Ok(target)
}
