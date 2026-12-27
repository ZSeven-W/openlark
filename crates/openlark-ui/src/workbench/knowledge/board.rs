use super::*;
use openlark_core::{project, BoardNode, WhiteboardDoc};

fn create(v: &mut View, c: &mut Ctx) {
    let title = v
        .workbench
        .value("knowledge-canvas-title")
        .trim()
        .to_owned();
    if title.is_empty() || title.starts_with('.') || title.contains(['/', '\\', '#', '[', ']', '|'])
    {
        status(v, "请输入画布名称", "Enter a canvas name");
        return;
    }
    let space = v.active_workspace_id;
    if v.snapshot.docs.iter().any(|d| {
        d.workspace_id == space
            && d.parent_id.is_none()
            && !d.trashed
            && d.title.to_lowercase() == title.to_lowercase()
    }) {
        status(v, "同名文件已存在", "A file already has that name");
        return;
    }
    let id = project::add_item(&mut v.snapshot, None, &title, "board");
    if let Some(meta) = v.snapshot.docs.iter_mut().find(|d| d.id == id) {
        meta.workspace_id = space;
    }
    v.snapshot.boards.push(WhiteboardDoc {
        doc_id: id,
        title,
        revision: 1,
        nodes: vec![],
        edges: vec![],
    });
    v.workbench.knowledge.board = Some(id);
    v.workbench.set("knowledge-canvas-title", "");
    status(v, "空白画布已创建", "New canvas created");
    v.project_changed(c);
}
pub(super) fn attach(v: &mut View, board: u64, source: u64, anchor: &str, c: &mut Ctx) {
    let index = Index::new(&v.snapshot, v.active_workspace_id);
    if board == source || !index.pages.contains_key(&board) || index.hit(source, anchor).is_err() {
        status(
            v,
            "来源不可用，或目标指向自身",
            "Source unavailable or self-reference",
        );
        return;
    }
    let p = &index.pages[&source];
    let Ok(mut path) = repair::full_path(&index, source) else {
        status(v, "请选择唯一文件路径", "Choose an unambiguous path");
        return;
    };
    let kind = match p.meta.kind.as_str() {
        "design" => "project-design",
        "sheet" | "base" => "project-chart",
        _ => "project-paragraph",
    };
    if p.meta.kind == "doc" && !path.to_lowercase().ends_with(".md") && !path.ends_with(".base") {
        path.push_str(".md");
    }
    if !anchor.is_empty() {
        path.push('#');
        path.push_str(anchor)
    }
    let label = format!("[[{path}]]");
    let Some(target) = v.snapshot.boards.iter_mut().find(|b| b.doc_id == board) else {
        return;
    };
    if target.nodes.iter().any(|n| n.label == label) {
        status(v, "这条引用已在画布中", "Already on the canvas");
        return;
    }
    let i = target.nodes.len();
    let mut id = format!("source-{source}-{i}");
    while target.nodes.iter().any(|n| n.id == id) {
        id.push('_');
    }
    target.nodes.push(BoardNode {
        id,
        label,
        x: 80. + (i % 3) as f32 * 265.,
        y: 80. + (i / 3) as f32 * 130.,
        w: 235.,
        h: 102.,
        kind: kind.into(),
        color_hex: "#eaf0ff".into(),
    });
    target.revision = target.revision.saturating_add(1);
    v.workbench.knowledge.assigned = None;
    status(v, "已添加来源引用", "Reference added to canvas");
    v.project_changed(c);
}

pub fn render(ui: &Frame<'_>) -> Div {
    let mut root = column();
    let state = ui.state();
    let mut targets = row();
    let boards =
        ui.v.snapshot
            .boards
            .iter()
            .filter(|b| ui.index.pages.contains_key(&b.doc_id))
            .collect::<Vec<_>>();
    let selected = state.board.or_else(|| boards.first().map(|b| b.doc_id));
    for board in &boards {
        let id = board.doc_id;
        targets = targets.child(ui.button(
            &format!("knowledge-canvas-select-{id}"),
            &short(&ui.path(id), 18),
            selected == Some(id),
            move |v, _| {
                v.workbench.knowledge.board = Some(id);
            },
        ));
    }
    let create = ui
        .panel()
        .child(ui.heading(ui.l("选择项目画布", "Select project canvas")))
        .child(targets)
        .child(ui.input(
            "knowledge-canvas-title",
            ui.l("新建空白画布名称", "New canvas name"),
        ))
        .child(
            row()
                .child(ui.button("knowledge-add-board", ui.l("新建", "Create"), false, create))
                .child(ui.button(
                    "knowledge-canvas-import",
                    ui.l("导入与导出 .canvas", "Import / export .canvas"),
                    false,
                    |v, c| v.go_project("formats", c),
                )),
        );
    root = root.child(create);
    let Some(current) = boards.iter().find(|b| Some(b.doc_id) == selected) else {
        return root;
    };
    let board = current.doc_id;
    let source = state.assigned.unwrap_or(ui.id);
    let mut refs = row();
    let pattern = ui.value("knowledge-source-filter").trim().to_lowercase();
    for (&id, p) in ui
        .index
        .pages
        .iter()
        .filter(|(id, p)| **id != board && p.path.to_lowercase().contains(&pattern))
        .take(18)
    {
        let down = ui.e.clone();
        let set = ui.e.clone();
        refs = refs.child(
            h_flex()
                .id(format!("knowledge-canvas-note-{id}"))
                .px(10.)
                .h(31.)
                .items_center()
                .rounded(7.)
                .cursor(CursorStyle::Grabbing)
                .border_1()
                .border_color(if source == id {
                    ui.theme.kit.accent
                } else {
                    ui.theme.kit.border
                })
                .on_mouse_down(move |_, _, app| {
                    down.update(app, |v, c| {
                        v.workbench.knowledge.dragged = Some(id);
                        c.notify();
                        false
                    })
                })
                .on_click(move |_, _, app| {
                    set.update(app, |v, c| {
                        v.workbench.knowledge.assigned = Some(id);
                        v.workbench.knowledge.dragged = None;
                        c.notify();
                    })
                })
                .child(
                    text(short(&p.path, 18))
                        .size(12.5)
                        .color(ui.theme.kit.text_primary),
                ),
        );
    }
    let drop = ui.e.clone();
    let mut panel = ui
        .panel()
        .child(ui.heading(ui.l("拖入引用", "Drag a reference")))
        .child(ui.input(
            "knowledge-source-filter",
            ui.l("查找笔记、表格或设计稿", "Find a note, sheet or design"),
        ))
        .child(refs)
        .child(
            h_flex()
                .id("knowledge-canvas-drop")
                .w_full()
                .h(64.)
                .rounded(9.)
                .bg(ui.theme.active_bg)
                .items_center()
                .justify_center()
                .on_mouse_up(move |_, _, app| {
                    drop.update(app, |v, c| {
                        if let Some(item) = v.workbench.knowledge.dragged.take() {
                            attach(v, board, item, "", c);
                            c.notify();
                            true
                        } else {
                            false
                        }
                    })
                })
                .child(
                    text(ui.l(
                        "拖到这里，或点选后插入",
                        "Drop here or select an item to insert",
                    ))
                    .size(13.)
                    .color(ui.theme.kit.accent),
                ),
        );
    if let Some(p) = ui.index.pages.get(&source).filter(|p| p.meta.id != board) {
        let mut actions = row().child(ui.button(
            "knowledge-pin-source",
            &format!("{} {}", ui.l("插入", "Insert"), short(&p.path, 16)),
            true,
            move |v, c| attach(v, board, source, "", c),
        ));
        for (i, a) in p.doc.anchors.iter().take(12).enumerate() {
            let key = a.key.clone();
            actions = actions.child(ui.button(
                &format!("knowledge-canvas-anchor-{i}"),
                &format!("#{}", short(&key, 13)),
                false,
                move |v, c| attach(v, board, source, &key, c),
            ));
        }
        panel = panel.child(actions);
    }
    root = root.child(panel);
    let mut detail = ui
        .panel()
        .child(ui.heading(&current.title))
        .child(ui.caption(&format!(
            "{} {} · {} {}",
            current.nodes.len(),
            ui.l("个节点", "nodes"),
            current.edges.len(),
            ui.l("条连线", "edges")
        )))
        .child(ui.open(board, 0, "knowledge-open-canvas"));
    for (i, node) in current.nodes.iter().enumerate().take(80) {
        for (j, link) in links::inline(&node.label).into_iter().enumerate().take(4) {
            if let Ok(hit) = ui.index.resolve(board, &link) {
                let value = ui.index.preview(&hit);
                let mut edit = row()
                    .child(ui.choose(hit.id, &format!("knowledge-board-ref-{i}-{j}")))
                    .child(ui.open(hit.id, hit.line, &format!("knowledge-board-jump-{i}-{j}")));
                if node.kind == "project-chart" {
                    edit = edit.child(ui.button(
                        &format!("knowledge-board-chart-{i}-{j}"),
                        ui.l("绑定图表", "Bind chart"),
                        false,
                        |v, c| v.go_project("references", c),
                    ));
                }
                detail = detail.child(edit);
                if !value.is_empty() {
                    detail = detail.child(ui.caption(&short(&value, 100)));
                }
            } else {
                detail = detail
                    .child(ui.caption(ui.l("有引用已失效或不可用", "A reference is unavailable")));
            }
        }
    }
    root.child(detail)
}
