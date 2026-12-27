use super::{Field, Material};
use crate::{
    openpencil::{self, OpDocument, OpNode, OpNodeKind, OpSize},
    WorkspaceSnapshot,
};

fn displayable(text: &str) -> bool {
    // Release a display value, never a link target, file-system path, or a
    // piece of application markup. The owner must intentionally opt in to
    // every displayed field, including computed values.
    if text.trim().is_empty()
        || text.len() > 4096
        || text.chars().any(|c| c.is_control() && c != '\t')
    {
        return false;
    }
    let low = text.to_lowercase();
    ![
        "[[",
        "]]",
        "![",
        "](",
        "][",
        "<!--",
        "-->",
        "://",
        "file:",
        "data:",
        "blob:",
        "javascript:",
        "/api/",
        "/users/",
        "/home/",
        "\\",
        "../",
        "./",
        "~/",
        "<",
        ">",
        "#share=",
        "x-openlark",
        "openlark:",
        "{{",
        "}}",
        "%%",
        "|hidden|",
    ]
    .iter()
    .any(|bad| low.contains(bad))
        && !low.starts_with(['/', '[', '{', '='])
}

struct Collect(Vec<Field>);
impl Collect {
    fn add(&mut self, label: String, raw: &str, bar: Option<u32>, bounds: Option<[i32; 4]>) {
        if self.0.len() >= 4096 || !displayable(raw) {
            return;
        }
        self.0.push(Field {
            label,
            text: raw.trim().to_owned(),
            bar,
            bounds,
        });
    }
    fn line(&mut self, label: String, raw: &str) {
        self.add(label, raw, None, None)
    }
    fn doc(&mut self, md: &str) {
        let mut fence = None;
        let mut frontmatter = false;
        let mut comment = None;
        let mut design = String::new();
        let mut is_design = false;
        let mut design_no = 0;
        for (i, line) in md.lines().enumerate() {
            let text = line.trim().trim_start_matches('\u{feff}');
            if i == 0 && text == "---" {
                frontmatter = true;
                continue;
            }
            if frontmatter {
                if matches!(text, "---" | "...") {
                    frontmatter = false
                }
                continue;
            }
            if let Some(close) = comment {
                if text.contains(close) {
                    comment = None;
                }
                continue;
            }
            if let Some(mark) = fence {
                if text.starts_with(mark) {
                    if is_design {
                        design_no += 1;
                        if let Ok(op) = OpDocument::from_op_json(&design) {
                            self.design(&op, design_no)
                        }
                        design.clear();
                    }
                    fence = None;
                } else if is_design {
                    design.push_str(line);
                    design.push('\n');
                }
                continue;
            }
            if text.starts_with("```") || text.starts_with("~~~") {
                fence = Some(if text.starts_with("```") {
                    "```"
                } else {
                    "~~~"
                });
                is_design = text == "```openpencil";
                continue;
            }
            if let Some((_, rest)) = text.split_once("<!--") {
                if !rest.contains("-->") {
                    comment = Some("-->")
                }
                continue;
            }
            if let Some((_, rest)) = text.split_once("%%") {
                if !rest.contains("%%") {
                    comment = Some("%%")
                }
                continue;
            }
            if text.starts_with(['|', '^'])
                || text.contains("](")
                || text.contains('`')
                || text.contains("[^")
                || text.contains("](<")
            {
                continue;
            }
            self.line(format!("¶ {}", i + 1), text.trim_start_matches('#').trim());
        }
    }
    fn design(&mut self, d: &OpDocument, design_no: usize) {
        // Never emit SVG, image URLs, metadata or hidden descendants. A
        // designer can approve visible geometry and text separately. Never
        // use arbitrary node names, fills or theme variables as CSS.
        fn size(raw: Option<OpSize>) -> i32 {
            match raw {
                Some(OpSize::Fixed(x)) => x.max(0.) as i32,
                _ => 0,
            }
        }
        fn visit(
            dst: &mut Collect,
            nodes: &[OpNode],
            prefix: &str,
            depth: usize,
            num: &mut usize,
            origin: (f32, f32),
        ) {
            if depth > 32 {
                return;
            }
            for n in nodes.iter().filter(|n| n.visible && n.opacity > 0.) {
                let pos = (origin.0 + n.x.unwrap_or(0.), origin.1 + n.y.unwrap_or(0.));
                let rect = Some([pos.0 as i32, pos.1 as i32, size(n.width), size(n.height)]);
                let shape = matches!(
                    n.node_type,
                    OpNodeKind::Rectangle
                        | OpNodeKind::Ellipse
                        | OpNodeKind::Frame
                        | OpNodeKind::Line
                );
                if shape {
                    *num += 1;
                    let fill = n
                        .fill
                        .iter()
                        .find_map(|f| f.primary_color())
                        .filter(|c| {
                            c.len() == 7
                                && c.starts_with('#')
                                && c[1..].bytes().all(|v| v.is_ascii_hexdigit())
                        })
                        .unwrap_or("");
                    dst.add(
                        format!("{prefix} · {}", *num),
                        &format!("{} {fill}", n.node_type.as_str()),
                        None,
                        rect,
                    );
                }
                if n.node_type == OpNodeKind::Text {
                    if let Some(t) = n.content.as_deref() {
                        *num += 1;
                        dst.add(format!("{prefix} · {}", *num), t, None, rect)
                    }
                }
                visit(dst, &n.children, prefix, depth + 1, num, pos);
            }
        }
        for (i, page) in d.pages.iter().enumerate() {
            visit(
                self,
                &page.children,
                &format!("OP {design_no}.{}", i + 1),
                0,
                &mut 0,
                (0., 0.),
            );
        }
    }
}

pub fn candidates(s: &WorkspaceSnapshot, id: u64) -> Option<Material> {
    let d = s.docs.iter().find(|d| d.id == id && !d.trashed)?;
    // The model has no visibility flag for legacy sheet cells. There is no
    // default "all columns" option; each display cell is selected separately.
    let mut items = Collect(Vec::new());
    match d.kind.as_str() {
        "doc" | "wiki" | "design" => {
            let doc = s.doc_contents.iter().find(|doc| doc.doc_id == id)?;
            if d.kind == "design" {
                if let Ok(op) = openpencil::OpDocument::from_op_json(&doc.markdown) {
                    items.design(&op, 1)
                } else if doc.markdown.trim_start().starts_with("```openpencil") {
                    items.doc(&doc.markdown)
                }
            } else {
                items.doc(&doc.markdown)
            }
        }
        "sheet" => {
            let book = s.sheets.iter().find(|book| book.doc_id == id)?;
            for (i, sheet) in book.sheets.iter().enumerate() {
                for cell in &sheet.cells {
                    if items.0.len() >= 4096 {
                        break;
                    }
                    let (col, row) = (cell.col, cell.row);
                    if col >= 16384 || row >= 1_048_576 {
                        continue;
                    }
                    let label = format!(
                        "S{} · {}{}",
                        i + 1,
                        crate::model::col_index_to_letters(col),
                        row + 1
                    );
                    let value = &cell.computed;
                    let bar = value.parse::<u32>().ok();
                    items.add(label, value, bar, None)
                }
            }
        }
        "base" => {
            let t = s.bases.iter().find(|t| t.doc_id == id)?;
            for (i, r) in t.records.iter().enumerate() {
                items.line(format!("#{} · A", i + 1), &r.title);
                items.line(format!("#{} · B", i + 1), r.status.label());
                items.add(
                    format!("#{} · C", i + 1),
                    &format!("{}%", r.progress),
                    Some(u32::from(r.progress)),
                    None,
                );
            }
        }
        "slides" => {
            let deck = s.slides.iter().find(|deck| deck.doc_id == id)?;
            for (i, p) in deck.pages.iter().enumerate() {
                let page = i + 1;
                items.line(format!("P{page} · T"), &p.title);
                items.line(format!("P{page} · S"), &p.subtitle);
                for (j, line) in p.bullets.iter().enumerate() {
                    items.line(format!("P{page} · ¶{}", j + 1), line)
                }
                for (j, el) in p.elements.iter().enumerate() {
                    let area = format!("P{page} · R{}", j + 1);
                    let bounds = Some([el.x, el.y, el.w, el.h]);
                    items.add(format!("{area} · T"), &el.title, None, bounds);
                    items.add(format!("{area} · B"), &el.body, None, bounds);
                    for (k, (label, amount)) in el.bars.iter().enumerate() {
                        items.add(
                            format!("{area} · #{}", k + 1),
                            &format!("{label} · {amount}"),
                            Some(*amount),
                            bounds,
                        )
                    }
                    for (r, row) in el.rows.iter().enumerate() {
                        for (c, v) in row.iter().enumerate() {
                            items.add(format!("{area} · {}.{}", r + 1, c + 1), v, None, bounds)
                        }
                    }
                }
            }
        }
        "board" | "whiteboard" => {
            let board = s.boards.iter().find(|b| b.doc_id == id)?;
            for (i, n) in board.nodes.iter().enumerate() {
                items.add(
                    format!("◇ {}", i + 1),
                    &n.label,
                    None,
                    Some([n.x as i32, n.y as i32, n.w as i32, n.h as i32]),
                );
            }
        }
        _ => return None,
    }
    let title = if displayable(&d.title) && d.title.chars().count() <= 160 {
        d.title.clone()
    } else {
        "—".into()
    };
    Some(Material {
        doc: id,
        title,
        kind: d.kind.clone(),
        fields: items.0,
    })
}
