use super::*;
use crate::block_editor::{BlockKind, DocBlock};

pub(crate) struct Inline<'a> {
    ui: Frame<'a>,
}
impl<'a> Inline<'a> {
    /// Build one index per document pass, not one per rendered block.
    pub(crate) fn from_view(
        v: &'a View,
        theme: OpenLarkTheme,
        e: Action,
        win: &'a Window,
        width: f32,
    ) -> Option<Self> {
        if !v.doc_blocks.iter().any(|b| b.text.contains("[[")) {
            return None;
        }
        let index = Index::new(&v.snapshot, v.active_workspace_id);
        let id = v.active_doc_id;
        if !index.pages.contains_key(&id) {
            return None;
        }
        Some(Self {
            ui: Frame {
                v,
                theme,
                e,
                win,
                width,
                index,
                id,
            },
        })
    }
    pub(crate) fn render(&self, block: &DocBlock, active: bool) -> Option<Div> {
        if !block.text.contains("[[") || block.kind.is_rich() || block.kind == BlockKind::Code {
            return None;
        }
        let ui = &self.ui;
        let bid = block.id;
        let id = ui.id;
        let mut out = column().gap(4.);
        let mut show = false;
        if active && !ui.v.doc_locked {
            if let Some((_, needle)) = links::completion(&block.text, block.caret) {
                let choices = ui.index.suggest(id, needle, 5);
                let mut picker = ui.panel().gap(4.).p(9.);
                picker = picker.child(
                    ui.caption(ui.l("链接到页面、标题或块", "Link a page, heading or block")),
                );
                for (i, s) in choices.iter().enumerate() {
                    let argument = s.target();
                    let target = s.id;
                    let label = short(&argument, ((ui.width - 84.) / 14.).max(9.) as usize);
                    let click = ui.e.clone();
                    picker = picker.child(
                        h_flex()
                            .id(format!("wiki-complete-{bid}-{i}"))
                            .w_full()
                            .h(29.)
                            .px(9.)
                            .items_center()
                            .rounded(6.)
                            .cursor_pointer()
                            .bg(ui.theme.canvas_bg)
                            .hover(|s| s.bg(ui.theme.active_bg))
                            .a11y_label(argument.clone())
                            .a11y_role(jian_ui::accesskit::Role::Button)
                            .on_click(move |_, win, app| {
                                click.update(app, |v, c| {
                                    complete(v, id, bid, Some(target), &argument, win, c)
                                })
                            })
                            .child(text(label).size(13.).color(ui.theme.kit.accent)),
                    );
                }
                if !needle.trim().is_empty()
                    && !needle.contains(['#', '/', '\\', '|'])
                    && ui.index.lookup(id, needle) == Err(Issue::Unavailable)
                {
                    let arg = needle.trim().to_owned();
                    let click = ui.e.clone();
                    picker = picker.child(
                        h_flex()
                            .id(format!("wiki-create-{bid}"))
                            .h(30.)
                            .px(9.)
                            .items_center()
                            .rounded(6.)
                            .cursor_pointer()
                            .hover(|s| s.bg(ui.theme.active_bg))
                            .child(
                                text(format!("＋ {} {}", ui.l("新建", "New"), short(&arg, 18)))
                                    .size(13.)
                                    .color(ui.theme.kit.accent),
                            )
                            .on_click(move |_, win, app| {
                                click.update(app, |v, c| complete(v, id, bid, None, &arg, win, c))
                            }),
                    );
                } else if choices.is_empty() {
                    picker = picker.child(ui.caption(ui.l("没有匹配项", "No matches")));
                }
                out = out.child(picker);
                show = true;
            }
        }
        let mut pills = row().gap(4.);
        let mut has_pills = false;
        for (i, link) in links::inline(&block.text).into_iter().enumerate().take(16) {
            show = true;
            if link.embed {
                if let Some(name) = link.target.strip_prefix('?') {
                    let graph = ui.index.graph();
                    if let Some(ids) = query::preview(
                        &ui.v.snapshot,
                        ui.v.active_workspace_id,
                        name,
                        &ui.index,
                        &graph,
                    ) {
                        let mut list = ui.panel().p(10.).gap(6.).child(ui.heading(&format!(
                            "{}  ·  {}",
                            name,
                            ids.len()
                        )));
                        for peer in ids.iter().take(12) {
                            let page = &ui.index.pages[peer];
                            let to = *peer;
                            list = list.child(ui.button(
                                &format!("wiki-query-{bid}-{i}-{peer}"),
                                &short(&page.path, 24),
                                false,
                                move |v, c| jump(v, to, 0, c),
                            ));
                        }
                        out = out.child(list);
                    } else {
                        out =
                            out.child(ui.caption(ui.l("查询不存在或已移除", "Query unavailable")));
                    }
                    continue;
                }
            }
            let key = format!("wiki-target-{bid}-{i}");
            let hit = ui.index.resolve(id, &link);
            let label = if !link.label.is_empty() {
                &link.label
            } else if !link.target.is_empty() {
                &link.target
            } else {
                &link.anchor
            };
            let shown = short(label, if ui.width < 460. { 13 } else { 24 });
            let hover = ui.win.is_element_hovered(&key.clone().into());
            if let Ok(ref h) = hit {
                if link.embed || hover {
                    let preview = ui.index.preview(h);
                    let mut panel = ui.panel().p(9.).gap(4.);
                    if link.embed {
                        panel = panel.child(ui.heading(&ui.path(h.id)));
                    }
                    panel = panel
                        .child(ui.caption(&short(&preview, if link.embed { 310 } else { 130 })));
                    out = out.child(panel);
                }
            }
            let caption = match &hit {
                Ok(_) => format!("↗ {shown}"),
                Err(Issue::Ambiguous) => ui.l("重名，选择路径", "Ambiguous path").to_string(),
                Err(_) => ui.l("引用不可用", "Unavailable link").to_string(),
            };
            let anchor = link.anchor.clone();
            let search = link.target.clone();
            let ink = if hit.is_ok() {
                ui.theme.kit.accent
            } else {
                ui.theme.kit.text_secondary
            };
            let click = ui.e.clone();
            pills = pills.child(
                h_flex()
                    .id(key)
                    .h(25.)
                    .px(8.)
                    .rounded(6.)
                    .bg(ui.theme.active_bg)
                    .items_center()
                    .cursor_pointer()
                    .a11y_label(caption.clone())
                    .a11y_role(jian_ui::accesskit::Role::Button)
                    .hover(|s| s.bg(ui.theme.hover_bg))
                    .on_click(move |_, _, app| {
                        click.update(app, |v, c| {
                            select(v, id, c);
                            let k = &mut v.workbench.knowledge;
                            k.tab = Section::Links;
                            if let Ok(h) = &hit {
                                k.pane = Some((h.id, anchor.clone()));
                            } else {
                                v.workbench.set("knowledge-lookup", search.clone())
                            }
                        })
                    })
                    .child(text(caption).size(12.).weight(550).color(ink)),
            );
            has_pills = true;
        }
        if has_pills {
            out = out.child(pills);
        }
        if show {
            Some(out)
        } else {
            None
        }
    }
}

fn complete(
    v: &mut View,
    doc: u64,
    bid: u64,
    existing: Option<u64>,
    argument: &str,
    win: &mut Window,
    c: &mut Ctx,
) {
    if v.active_doc_id != doc || v.doc_locked {
        return;
    }
    let Some(idx) = v.doc_blocks.iter().position(|b| b.id == bid) else {
        return;
    };
    let block = &v.doc_blocks[idx];
    let Some((range, typed)) = links::completion(&block.text, block.caret) else {
        return;
    };
    let space = v.active_workspace_id;
    let target = if let Some(expected) = existing {
        let index = Index::new(&v.snapshot, space);
        let (path, anchor) = argument.split_once('#').unwrap_or((argument, ""));
        if index.lookup(doc, path) != Ok(expected) || index.hit(expected, anchor).is_err() {
            return;
        }
        argument.to_owned()
    } else {
        if typed.trim() != argument {
            return;
        }
        let Some(to) = query::create_note(&mut v.snapshot, space, doc, argument) else {
            return;
        };
        let index = Index::new(&v.snapshot, space);
        let Ok(path) = repair::full_path(&index, to) else {
            return;
        };
        v.refresh_drive_tree(c);
        path
    };
    let replacement = format!("[[{target}]]");
    v.push_doc_undo();
    let editor = &mut v.doc_blocks[idx];
    editor.caret = range.start + replacement.len();
    editor.text.replace_range(range, &replacement);
    v.focus_block(bid, Some(win));
    v.sync_doc_blocks_to_snapshot(c);
    c.notify();
}
