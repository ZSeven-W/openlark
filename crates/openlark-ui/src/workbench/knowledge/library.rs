use super::*;

pub fn render(ui: &Frame<'_>) -> Div {
    let id = ui.id;
    let graph = ui.index.graph();
    let mut root = column().gap(16.);
    if let Some((target, anchor)) = &ui.state().pane {
        if let Ok(hit) = ui.index.hit(*target, anchor) {
            root = root.child(split(ui, &hit));
        } else {
            root = root.child(ui.caption(ui.l("来源不可用", "Source unavailable")))
        }
    }
    let typed = ui
        .value("knowledge-lookup")
        .trim()
        .trim_start_matches("[[")
        .trim_end_matches("]]");
    let mut finder = ui
        .panel()
        .child(
            row()
                .child(crate::icons::link(18., ui.theme.kit.accent))
                .child(ui.heading(ui.l("双链与块引用", "Wiki links & block references"))),
        )
        .child(ui.input(
            "knowledge-lookup",
            ui.l(
                "搜索标题、别名、目录或 页面#^块",
                "Find by title, alias, path or page#^block",
            ),
        ));
    if !typed.is_empty() {
        let matches = ui.index.suggest(id, typed, 8);
        for (i, s) in matches.iter().enumerate() {
            let path = s.target();
            let to = s.id;
            let key = s.anchor.clone();
            let mut result = row().child(ui.button(
                &format!("knowledge-preview-{i}"),
                &short(&path, 24),
                false,
                move |v, _| {
                    v.workbench.knowledge.pane = Some((to, key.clone()));
                },
            ));
            if ui.page().meta.kind == "doc" {
                for embed in [false, true] {
                    let reference = format!("{}[[{path}]]", if embed { "!" } else { "" });
                    let label = if embed {
                        ui.l("嵌入", "Embed")
                    } else {
                        ui.l("引用", "Link")
                    };
                    result = result.child(ui.button(
                        &format!("knowledge-insert-{i}-{embed}"),
                        label,
                        false,
                        move |v, c| append(v, id, &reference, c),
                    ));
                }
            }
            finder = finder.child(result);
        }
        if ui.index.lookup(id, typed) == Err(Issue::Unavailable)
            && !typed.contains(['#', '/', '\\'])
        {
            let title = typed.to_owned();
            finder = finder.child(ui.button(
                "knowledge-create-note",
                ui.l("新建此笔记", "New note"),
                true,
                move |v, c| {
                    if let Some(to) =
                        query::create_note(&mut v.snapshot, v.active_workspace_id, id, &title)
                    {
                        v.project_changed(c);
                        select(v, to, c);
                    } else {
                        status(v, "标题无效或存在重名", "Invalid or duplicate title")
                    }
                },
            ));
        }
    } else {
        finder = finder.child(ui.caption(ui.l(
            "在正文输入 [[ 选择页面。用 # 选择标题，#^ 选择块，![[…]] 嵌入内容。",
            "Type [[ in a note to link. Use # for headings, #^ for blocks, and ![[…]] to embed.",
        )));
    }
    root = root.child(finder);
    let inbound = graph
        .edges
        .iter()
        .filter(|e| e.to == id)
        .collect::<Vec<_>>();
    let mut incoming = ui.panel().child(ui.heading(&format!(
        "{} · {}",
        ui.l("反向链接", "Backlinks"),
        inbound.len()
    )));
    if inbound.is_empty() {
        incoming = incoming.child(ui.caption(ui.l(
            "其他笔记引用本页后，来源段落会显示在这里。",
            "When another note links here, its source paragraph appears here.",
        )));
    }
    for (i, e) in inbound.iter().take(24).enumerate() {
        let p = &ui.index.pages[&e.from];
        incoming = incoming
            .child(
                row()
                    .child(ui.choose(e.from, &format!("knowledge-back-{i}")))
                    .child(ui.open(e.from, e.line, &format!("knowledge-jump-{i}"))),
            )
            .child(crate::text_wrap::wrapped_text(
                &short(p.text.lines().nth(e.line).unwrap_or_default(), 108),
                ((if ui.width >= 865. {
                    ui.width / 2.
                } else {
                    ui.width
                } - 54.)
                    / 13.)
                    .max(10.) as usize,
                12.5,
                ui.theme.kit.text_secondary,
                400,
            ));
    }
    let saved = Saved::read(&ui.v.snapshot, ui.v.active_workspace_id);
    let mentions = ui.index.mentions(id, &saved.ignored, 40);
    let mut suggestions = ui
        .panel()
        .child(ui.heading(ui.l("未链接提及", "Unlinked mentions")));
    if mentions.is_empty() {
        suggestions = suggestions.child(ui.caption(ui.l(
            "没有新的名称或别名命中",
            "No new mentions of this title or alias",
        )));
    }
    for (i, m) in mentions.into_iter().enumerate() {
        let key = m.key.clone();
        let from = m.from;
        let line = m.line;
        suggestions = suggestions
            .child(crate::text_wrap::wrapped_text(
                &format!("{} · {}", short(&ui.path(from), 35), short(&m.excerpt, 96)),
                ((if ui.width >= 865. {
                    ui.width / 2.
                } else {
                    ui.width
                } - 54.)
                    / 13.)
                    .max(10.) as usize,
                12.5,
                ui.theme.kit.text_secondary,
                400,
            ))
            .child(
                row()
                    .child(ui.open(from, line, &format!("knowledge-locate-{i}")))
                    .child(ui.button(
                        &format!("knowledge-mention-{i}"),
                        ui.l("确认补链", "Link"),
                        true,
                        move |v, c| match repair::link_mention(
                            &v.snapshot,
                            v.active_workspace_id,
                            &m,
                        ) {
                            Ok(plan) => apply(v, plan, c),
                            Err(_) => status(
                                v,
                                "提及已失效，请重新选择",
                                "This mention changed. Select it again.",
                            ),
                        },
                    ))
                    .child(ui.link(
                        &format!("knowledge-ignore-{i}"),
                        ui.l("忽略", "Ignore"),
                        false,
                        move |v, c| {
                            let space = v.active_workspace_id;
                            let mut data = Saved::read(&v.snapshot, space);
                            data.ignored.insert(key.clone());
                            if data.save(&mut v.snapshot, space) {
                                v.workbench.knowledge.pending_ignore = Some(key.clone());
                                v.project_changed(c);
                            }
                        },
                    )),
            );
    }
    if ui.width >= 865. {
        let side = (ui.width - 16.) / 2.;
        root.child(
            h_flex()
                .items_start()
                .w_full()
                .gap(16.)
                .child(incoming.w(side))
                .child(suggestions.w(side)),
        )
    } else {
        root.child(incoming).child(suggestions)
    }
}

fn split(ui: &Frame<'_>, hit: &Hit) -> Div {
    let id = ui.id;
    let to = hit.id;
    let current = ui.page();
    let line = current
        .doc
        .links
        .iter()
        .find(|l| ui.index.resolve(id, l).as_ref() == Ok(hit))
        .map_or(0, |link| link.line);
    let snippet = current
        .text
        .lines()
        .skip(line)
        .take(4)
        .collect::<Vec<_>>()
        .join("\n");
    let source = ui.index.preview(hit);
    let mut box_ = if ui.width > 550. {
        h_flex().w_full().items_start().gap(10.)
    } else {
        column()
    };
    for (i, (page, content, ln)) in [(id, snippet, line), (to, source, hit.line)]
        .into_iter()
        .enumerate()
    {
        let width = if ui.width > 550. {
            (ui.width - 10.) / 2.
        } else {
            ui.width
        };
        let pane = ui
            .panel()
            .w(width)
            .child(ui.heading(&short(&ui.path(page), (width / 14.).max(10.) as usize - 3)))
            .child(crate::text_wrap::wrapped_text(
                &short(&content, 340),
                ((width - 32.) / 12.).max(10.) as usize,
                13.,
                ui.theme.kit.text_primary,
                400,
            ))
            .child(ui.open(page, ln, &format!("knowledge-split-{i}")));
        box_ = box_.child(pane);
    }
    box_
}

pub(super) fn append(v: &mut View, id: u64, value: &str, c: &mut Ctx) {
    let Some(doc) = v.snapshot.doc_contents.iter().find(|d| d.doc_id == id) else {
        status(v, "请选择一篇文档", "Choose a note");
        return;
    };
    let next = format!("{}\n\n{}", doc.markdown, value);
    if let Ok(plan) = repair::replace_note(&v.snapshot, v.active_workspace_id, id, next) {
        apply(v, plan, c);
    }
}
