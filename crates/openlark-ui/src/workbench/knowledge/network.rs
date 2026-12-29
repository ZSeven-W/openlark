use super::*;

pub(super) fn relation(ui: &Frame<'_>, kind: Relation) -> (&'static str, Color) {
    match kind {
        Relation::Task => (ui.l("任务", "Task"), ui.theme.status_rev_fg),
        Relation::Dependency => (ui.l("依赖", "Dependency"), ui.theme.memory_accent),
        Relation::Delivery => (ui.l("交付", "Delivery"), ui.theme.kit.accent),
        Relation::Reference => (ui.l("引用", "Reference"), ui.theme.kit.text_secondary),
    }
}

pub fn graph(ui: &Frame<'_>) -> Div {
    let graph = ui.index.graph();
    let state = ui.state();
    let mut root = column();
    let mut toolbar = row()
        .child(crate::icons::network(18., ui.theme.kit.accent))
        .child(ui.heading(ui.l("展开范围", "Explore")));
    for (depth, label) in [
        (false, ui.l("一跳", "1 hop")),
        (true, ui.l("两跳", "2 hops")),
    ] {
        toolbar = toolbar.child(ui.button(
            &format!("knowledge-depth-{depth}"),
            label,
            depth == state.depth,
            move |v, _| {
                v.workbench.knowledge.depth = depth;
            },
        ))
    }
    toolbar = toolbar.child(ui.button(
        "knowledge-all-paragraphs",
        ui.l("整篇", "All blocks"),
        state.selection.is_none(),
        |v, _| v.workbench.knowledge.selection = None,
    ));
    let mut lines = BTreeSet::new();
    for link in &ui.page().doc.links {
        let line = link.line;
        if lines.len() < 14 && lines.insert(line) {
            toolbar = toolbar.child(ui.link(
                &format!("knowledge-line-{line}"),
                &format!("L{}", line + 1),
                state.selection == Some(line),
                move |v, _| v.workbench.knowledge.selection = Some(line),
            ));
        }
    }
    let mut panel = ui.panel().child(toolbar).child(ui.input(
        "knowledge-filter",
        ui.l(
            "目录 path:　标签 tag:　日期 since: / until:",
            "Filter by path:, tag:, since: or until:",
        ),
    ));
    if let Some(line) = state.selection {
        panel = panel.child(ui.caption(&short(
            ui.page().text.lines().nth(line).unwrap_or_default(),
            96,
        )));
    }
    let Some(query) = Query::parse(ui.value("knowledge-filter")) else {
        return root.child(panel).child(ui.caption(ui.l(
            "检查筛选条件，日期格式为 YYYY-MM-DD",
            "Check the filter and use YYYY-MM-DD for dates.",
        )));
    };
    let matches = |id: &u64| {
        ui.index
            .pages
            .get(id)
            .is_some_and(|p| query.matches(p, &ui.index, &graph))
    };
    let local = graph.local(ui.id, state.selection, if state.depth { 2 } else { 1 });
    let visible = local
        .into_iter()
        .filter(|e| (e.from == ui.id || matches(&e.from)) && (e.to == ui.id || matches(&e.to)))
        .collect::<Vec<_>>();
    if !visible.is_empty() {
        let mut legend = row();
        for kind in [
            Relation::Reference,
            Relation::Task,
            Relation::Dependency,
            Relation::Delivery,
        ] {
            let count = visible.iter().filter(|e| e.kind == kind).count();
            if count == 0 {
                continue;
            }
            let (name, ink) = relation(ui, kind);
            legend = legend.child(
                h_flex()
                    .gap(6.)
                    .items_center()
                    .px(4.)
                    .child(div().w(8.).h(8.).rounded(4.).bg(ink))
                    .child(
                        text(format!("{name}  {count}"))
                            .size(12.)
                            .color(ui.theme.kit.text_secondary),
                    ),
            );
        }
        panel = panel
            .child(map::render(ui, &visible))
            .child(legend)
            .child(div().h(1.).w_full().bg(ui.theme.kit.border));
    }
    let mut count = 0;
    for (i, e) in visible.into_iter().take(48).enumerate() {
        let (kind, ink) = relation(ui, e.kind);
        let from = e.from;
        let to = e.to;
        let source = short(&ui.path(from), if ui.width < 540. { 8 } else { 18 });
        let target = short(&ui.path(to), if ui.width < 540. { 8 } else { 18 });
        let edge = row()
            .child(ui.link(
                &format!("knowledge-edge-a-{i}"),
                &source,
                from == ui.id,
                move |v, c| select(v, from, c),
            ))
            .child(text(format!("{kind}  →")).size(12.).color(ink).weight(600))
            .child(ui.link(
                &format!("knowledge-edge-b-{i}"),
                &target,
                to == ui.id,
                move |v, c| select(v, to, c),
            ))
            .child(ui.open(from, e.line, &format!("knowledge-paragraph-{i}")));
        panel = panel.child(edge);
        count += 1;
    }
    if count == 0 {
        panel = panel.child(
            v_flex()
                .items_center()
                .w_full()
                .gap(9.)
                .py(28.)
                .rounded(10.)
                .bg(ui.theme.surface_subtle)
                .child(crate::icons::network(26., ui.theme.kit.text_muted))
                .child(ui.caption(ui.l(
                    "此范围内没有关联，试试切换段落或扩大范围。",
                    "No connections here. Select another paragraph or expand the scope.",
                ))),
        );
    }
    root = root.child(panel);
    let mut issues = ui
        .panel()
        .child(ui.heading(ui.l("全库检查", "Workspace health")));
    issues = issues.child(ui.caption(&format!(
        "{} {}  ·  {} {}",
        graph.broken.len(),
        ui.l("条失效引用", "unresolved links"),
        graph.isolated.len(),
        ui.l("篇孤立内容", "isolated items")
    )));
    for (i, (id, link, issue)) in graph
        .broken
        .iter()
        .filter(|e| matches(&e.0))
        .take(24)
        .enumerate()
    {
        let caption = match issue {
            Issue::MissingAnchor => ui.l("标题或块已变更", "Heading or block changed"),
            Issue::Unavailable => ui.l("不可用", "Unavailable"),
            Issue::Ambiguous => ui.l("路径重名", "Ambiguous"),
        };
        issues = issues.child(
            row()
                .child(ui.choose(*id, &format!("knowledge-issue-{i}")))
                .child(ui.caption(&format!(
                    "{} · {}",
                    caption,
                    short(&ui.index.pages[id].text[link.range.clone()], 33)
                )))
                .child(ui.open(*id, link.line, &format!("knowledge-locate-issue-{i}"))),
        );
    }
    let mut isolated = row();
    for id in graph.isolated.iter().filter(|id| matches(id)).take(24) {
        isolated = isolated.child(ui.choose(*id, &format!("knowledge-alone-{id}")))
    }
    root.child(issues.child(isolated))
}

pub fn repair(ui: &Frame<'_>) -> Div {
    if ui.page().meta.kind != "doc" {
        return ui.caption(ui.l(
            "选择一篇笔记以修复指向它的引用。",
            "Select a note to repair its incoming references.",
        ));
    }
    let id = ui.id;
    let mut root = column();
    let destination = ui.state().folder.unwrap_or(ui.page().meta.parent_id);
    let mut folders = row().child(ui.button(
        "knowledge-root",
        ui.l("根目录", "Root"),
        destination.is_none(),
        |v, _| {
            v.workbench.knowledge.folder = Some(None);
            v.workbench.knowledge.plan = None;
        },
    ));
    let space = ui.v.active_workspace_id;
    let s = &ui.v.snapshot;
    for d in s
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind == "folder" && d.workspace_id == space)
    {
        let path = openlark_core::project::path(s, d.id);
        if path.is_empty() {
            continue;
        }
        let folder = d.id;
        folders = folders.child(ui.button(
            &format!("knowledge-folder-{folder}"),
            &short(&path, 16),
            destination == Some(folder),
            move |v, _| {
                v.workbench.knowledge.folder = Some(Some(folder));
                v.workbench.knowledge.plan = None;
            },
        ))
    }
    let file = ui
        .panel()
        .child(ui.heading(ui.l("移动或重命名笔记", "Move or rename note")))
        .child(ui.input(
            "knowledge-title",
            ui.l(
                "新标题，留空则只移动",
                "New title, or leave blank to move only",
            ),
        ))
        .child(folders)
        .child(ui.button(
            "knowledge-preview-move",
            ui.l("预览路径变化", "Preview path change"),
            true,
            move |v, _| {
                let Some(meta) = v.snapshot.docs.iter().find(|d| d.id == id && !d.trashed) else {
                    return;
                };
                let title = v.workbench.value("knowledge-title").trim();
                let new = if title.is_empty() { &meta.title } else { title };
                let request = Rename::File {
                    title: new,
                    parent: destination,
                };
                show(v, repair::rename(&v.snapshot, space, id, request));
            },
        ));
    root = root.child(file);
    let mut anchors = row();
    for (i, a) in ui.page().doc.anchors.iter().take(32).enumerate() {
        let key = a.key.clone();
        anchors = anchors.child(ui.button(
            &format!("knowledge-anchor-{i}"),
            &short(&key, 15),
            ui.value("knowledge-anchor") == key,
            move |v, _| {
                v.workbench.set("knowledge-anchor", key.clone());
                v.workbench.knowledge.plan = None;
            },
        ))
    }
    let block = ui
        .panel()
        .child(ui.heading(ui.l("重命名标题或块 ID", "Rename a heading or block ID")))
        .child(anchors)
        .child(ui.input(
            "knowledge-anchor",
            ui.l("现有标题或 ^块标识", "Current heading or ^block-id"),
        ))
        .child(ui.input(
            "knowledge-replacement",
            ui.l("新标题或 ^块标识", "New heading or ^block-id"),
        ))
        .child(ui.button(
            "knowledge-preview-anchor",
            ui.l("预览引用变化", "Preview link changes"),
            false,
            move |v, _| {
                let request = Rename::Anchor {
                    old: v.workbench.value("knowledge-anchor"),
                    new: v.workbench.value("knowledge-replacement"),
                };
                show(v, repair::rename(&v.snapshot, space, id, request));
            },
        ));
    root = root.child(block);
    if let Some(plan) = &ui.state().plan {
        let mut summary = ui
            .panel()
            .child(ui.heading(ui.l("待确认的修改", "Changes awaiting review")));
        for (doc, count) in &plan.affected {
            summary =
                summary.child(ui.caption(&format!("{} · {count}", short(&ui.path(*doc), 46))));
        }
        summary = summary.child(ui.caption(&plan.summary));
        if !plan.uncertain.is_empty() {
            summary = summary.child(ui.caption(ui.l(
                "以下来源含重名或失效目标。歧义引用会保持原样，请逐一确认。",
                "These sources contain ambiguous links. They will remain unchanged.",
            )));
            for doc in &plan.uncertain {
                summary = summary.child(ui.caption(&ui.path(*doc)));
            }
        }
        summary = summary.child(
            row()
                .child(ui.button(
                    "knowledge-apply-plan",
                    ui.l("应用已预览的修改", "Apply previewed changes"),
                    true,
                    |v, c| {
                        if let Some(plan) = v.workbench.knowledge.plan.take() {
                            apply(v, plan, c);
                        }
                    },
                ))
                .child(ui.button(
                    "knowledge-cancel-plan",
                    ui.l("取消", "Cancel"),
                    false,
                    |v, _| v.workbench.knowledge.plan = None,
                )),
        );
        root = root.child(summary);
    }
    root
}
fn show(v: &mut View, result: Result<Plan, repair::Error>) {
    v.workbench.knowledge.plan = None;
    match result {
        Ok(plan) if !plan.is_empty() => {
            v.workbench.knowledge.plan = Some(plan);
            v.workbench.status.clear();
        }
        Ok(_) => status(v, "没有变更", "Nothing to change"),
        Err(_) => status(
            v,
            "来源、名称或路径有冲突，未修改任何文件",
            "Source or path conflict. Nothing was changed.",
        ),
    }
}
