//! Materialize value-only output in ordinary editor objects. No source names,
//! internal IDs, formulas or access tokens are copied into the displayed text.
use super::{authorize, Binding, Display, Error, Reading, Target};
use crate::model::*;

fn plain(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn markdown(s: &str) -> String {
    // Values are data, never instructions or live links.
    plain(s)
        .replace('|', "｜")
        .replace('[', "［")
        .replace(']', "］")
        .replace('<', "＜")
        .replace('>', "＞")
        .replace('`', "｀")
}

fn bars(r: &Reading) -> Result<Vec<(String, u32)>, Error> {
    if r.rows.iter().flatten().all(String::is_empty) {
        return Ok(Vec::new());
    }
    let mut points = vec![];
    for (i, row) in r.rows.iter().enumerate() {
        let last = row.last().map(String::as_str).unwrap_or("").trim();
        let n = last.trim_end_matches('%').replace(',', "").parse::<u32>();
        let val = match n {
            Ok(n) => n,
            Err(_) if i == 0 && r.rows.len() > 1 => continue,
            _ => return Err(Error::Chart),
        };
        let name = if row.len() > 1 {
            plain(&row[0])
        } else {
            (i + 1).to_string()
        };
        points.push((name, val));
    }
    if points.is_empty() || points.len() > 5 {
        return Err(Error::Chart);
    }
    Ok(points)
}

impl Binding {
    pub fn paragraph(&self, r: &Reading) -> Result<String, Error> {
        let label = markdown(&self.caption);
        match self.display {
            Display::Value => {
                let value = r
                    .rows
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|s| markdown(s))
                            .collect::<Vec<_>>()
                            .join(" · ")
                    })
                    .collect::<Vec<_>>()
                    .join(" / ");
                Ok(format!(
                    "{label} · {}",
                    if value.is_empty() { "—" } else { &value }
                ))
            }
            Display::Chart => {
                let series = bars(r)?;
                let max = series.iter().map(|x| x.1).max().unwrap_or(1).max(1);
                Ok(format!(
                    "{label} · {}",
                    series
                        .iter()
                        .map(|(k, n)| {
                            let count = (*n as u64 * 8).div_ceil(max as u64) as usize;
                            format!("{} {} {n}", markdown(k), "▮".repeat(count))
                        })
                        .collect::<Vec<_>>()
                        .join("　")
                ))
            }
            Display::Table => {
                let cols = r.rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
                let mut lines = vec![
                    format!(
                        "| {label} |{}",
                        (1..cols)
                            .map(|i| format!(" {} |", i + 1))
                            .collect::<String>()
                    ),
                    format!("|{}", " --- |".repeat(cols)),
                ];
                for row in &r.rows {
                    let mut line = "|".to_string();
                    for col in 0..cols {
                        line.push_str(&format!(
                            " {} |",
                            row.get(col).map_or(String::new(), |s| markdown(s))
                        ));
                    }
                    lines.push(line);
                }
                Ok(lines.join("\n"))
            }
        }
    }

    pub fn locator(&self, ws: &WorkspaceSnapshot) -> Result<String, Error> {
        authorize(ws, self.target.id())?;
        match self.target {
            Target::Doc { doc } => {
                let body = &ws
                    .doc_contents
                    .iter()
                    .find(|d| d.doc_id == doc)
                    .ok_or(Error::Unavailable)?
                    .markdown;
                let at = unique(body, &self.paragraph(&self.accepted)?)?;
                Ok(format!("line:{}", body[..at].matches('\n').count()))
            }
            Target::Board { ref node, .. } => Ok(format!("node:{node}")),
            Target::Slide { doc, page, .. } => {
                let deck = ws
                    .slides
                    .iter()
                    .find(|d| d.doc_id == doc)
                    .ok_or(Error::Unavailable)?;
                let i = deck
                    .pages
                    .iter()
                    .position(|p| p.id == page)
                    .ok_or(Error::Unavailable)?;
                Ok(format!("slide:{i}"))
            }
        }
    }

    fn element(&self, id: u64, read: &Reading) -> Result<SlideElement, Error> {
        let mut el = SlideElement {
            id,
            kind: "text".into(),
            title: self.caption.clone(),
            body: String::new(),
            accent_hex: "#2264e5".into(),
            x: 80,
            y: 150,
            w: 360,
            h: 90,
            rows: vec![],
            bars: vec![],
        };
        match self.display {
            Display::Chart => {
                el.kind = "chart".into();
                el.bars = bars(read)?;
                el.h = 210;
            }
            Display::Table => {
                if read.rows.len() > 4 || read.rows.iter().any(|row| row.len() > 4) {
                    return Err(Error::SlideTable);
                }
                el.kind = "table".into();
                el.rows = read.rows.clone();
                el.h = 180;
            }
            Display::Value => el.body = self.paragraph(read)?,
        }
        Ok(el)
    }

    fn board_label(&self, r: &Reading) -> Result<String, Error> {
        Ok(self.paragraph(r)?.replace('\n', "  "))
    }

    pub(super) fn append(&mut self, ws: &mut WorkspaceSnapshot) -> Result<(), Error> {
        let meta = authorize(ws, self.target.id())?;
        match self.target.clone() {
            Target::Doc { doc } if meta.kind == "doc" => {
                let value = self.paragraph(&self.accepted)?;
                let content = ws
                    .doc_contents
                    .iter_mut()
                    .find(|d| d.doc_id == doc)
                    .ok_or(Error::Unavailable)?;
                if locate(&content.markdown, &value).next().is_some() {
                    return Err(Error::Ambiguous);
                }
                if !content.markdown.is_empty() {
                    content.markdown.push_str("\n\n")
                }
                content.markdown.push_str(&value);
                content.revision = content.revision.saturating_add(1);
            }
            Target::Slide { doc, page, .. } if meta.kind == "slides" => {
                let deck = ws
                    .slides
                    .iter_mut()
                    .find(|d| d.doc_id == doc)
                    .ok_or(Error::Unavailable)?;
                let id = deck
                    .pages
                    .iter()
                    .flat_map(|p| &p.elements)
                    .map(|e| e.id)
                    .max()
                    .unwrap_or_default()
                    .checked_add(1)
                    .ok_or(Error::Range)?;
                let pg = deck
                    .pages
                    .iter_mut()
                    .find(|p| p.id == page)
                    .ok_or(Error::Unavailable)?;
                let mut el = self.element(id, &self.accepted)?;
                el.x += ((pg.elements.len() % 6) * 28) as i32;
                el.y += ((pg.elements.len() % 6) * 26) as i32;
                pg.elements.push(el);
                self.target = Target::Slide {
                    doc,
                    page,
                    element: id,
                };
                deck.revision = deck.revision.saturating_add(1);
            }
            Target::Board { doc, .. } if meta.kind == "board" || meta.kind == "whiteboard" => {
                let board = ws
                    .boards
                    .iter_mut()
                    .find(|d| d.doc_id == doc)
                    .ok_or(Error::Unavailable)?;
                let mut node = format!("ref-{}", self.id);
                while board.nodes.iter().any(|b| b.id == node) {
                    node.push('x');
                }
                let label = self.board_label(&self.accepted)?;
                let pos = board.nodes.len() % 8;
                board.nodes.push(BoardNode {
                    id: node.clone(),
                    label,
                    x: 40. + (pos % 2) as f32 * 330.,
                    y: 50. + (pos / 2) as f32 * 130.,
                    w: 300.,
                    h: 88.,
                    color_hex: "#265bdb".into(),
                    kind: "sticky".into(),
                });
                board.revision = board.revision.saturating_add(1);
                self.target = Target::Board { doc, node };
            }
            _ => return Err(Error::Unavailable),
        }
        Ok(())
    }

    /// Update only the managed payload. Formatting, comments, shape position,
    /// speaker notes and unrelated edits survive both update and undo.
    pub(super) fn replace(&self, ws: &mut WorkspaceSnapshot, r: &Reading) -> Result<(), Error> {
        authorize(ws, self.target.id())?;
        let old = &self.accepted;
        match self.target {
            Target::Doc { doc } => {
                let content = ws
                    .doc_contents
                    .iter_mut()
                    .find(|d| d.doc_id == doc)
                    .ok_or(Error::Unavailable)?;
                let prev = self.paragraph(old)?;
                let next = self.paragraph(r)?;
                let pos = unique(&content.markdown, &prev)?;
                if prev != next && locate(&content.markdown, &next).next().is_some() {
                    return Err(Error::Ambiguous);
                }
                content.markdown.replace_range(pos..pos + prev.len(), &next);
                content.revision = content.revision.saturating_add(1);
            }
            Target::Board { doc, ref node } => {
                let board = ws
                    .boards
                    .iter_mut()
                    .find(|b| b.doc_id == doc)
                    .ok_or(Error::Unavailable)?;
                let b = board
                    .nodes
                    .iter_mut()
                    .find(|n| n.id == *node)
                    .ok_or(Error::Edited)?;
                if b.label != self.board_label(old)? {
                    return Err(Error::Edited);
                }
                b.label = self.board_label(r)?;
                board.revision = board.revision.saturating_add(1);
            }
            Target::Slide { doc, page, element } => {
                let deck = ws
                    .slides
                    .iter_mut()
                    .find(|d| d.doc_id == doc)
                    .ok_or(Error::Unavailable)?;
                let e = deck
                    .pages
                    .iter_mut()
                    .find(|p| p.id == page)
                    .and_then(|p| p.elements.iter_mut().find(|e| e.id == element))
                    .ok_or(Error::Edited)?;
                let prev = self.element(element, old)?;
                let next = self.element(element, r)?;
                if prev.kind != e.kind {
                    return Err(Error::Edited);
                }
                match self.display {
                    Display::Chart if prev.bars == e.bars => e.bars = next.bars,
                    Display::Table if prev.rows == e.rows => e.rows = next.rows,
                    Display::Value if prev.body == e.body => e.body = next.body,
                    _ => return Err(Error::Edited),
                }
                deck.revision = deck.revision.saturating_add(1);
            }
        }
        Ok(())
    }
}

// Only whole, uniquely identified paragraphs may be replaced. In particular a
// moved paragraph still matches but a repeated or manually revised one does not.
fn locate<'a>(body: &'a str, needle: &'a str) -> impl Iterator<Item = usize> + 'a {
    body.match_indices(needle).filter_map(move |(i, _)| {
        let end = i + needle.len();
        ((i == 0 || body.as_bytes().get(i - 1) == Some(&b'\n'))
            && (end == body.len() || matches!(body.as_bytes()[end], b'\r' | b'\n')))
        .then_some(i)
    })
}
fn unique(body: &str, needle: &str) -> Result<usize, Error> {
    let mut found = locate(body, needle);
    let pos = found.next().ok_or(Error::Edited)?;
    if found.next().is_some() {
        return Err(Error::Ambiguous);
    }
    Ok(pos)
}
