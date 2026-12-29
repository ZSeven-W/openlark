use super::*;
pub(super) fn render(
    v: &View,
    t: OpenLarkTheme,
    e: Entity<View>,
    w: f32,
    win: &Window,
    mut col: Div,
) -> Div {
    let l = v.admin_extras.locale;
    let tr = |a: &'static str, b: &'static str| l.text(a, b);
    let state = &v.workbench.vault;
    if let Some(stage) = state.stage.as_ref() {
        col = col.child(
            text(format!(
                "{} · {}",
                tr("确认复制到", "Copy to"),
                state.destination.as_ref().map_or("—", |d| d.2.as_str())
            ))
            .size(15.)
            .weight(600)
            .color(t.kit.text_primary),
        );
        match stage {
            Review::Batch(names) => {
                for path in names {
                    col = col.child(text(short(path, 80)).size(13.).color(t.kit.text_primary));
                    if let Some(body) = state.local.files.get(path) {
                        col = col.child(preview(body, w, t));
                    }
                }
            }
            Review::Fragment(title, body) => {
                col = col.child(text(title.clone())).child(preview(body, w, t))
            }
            Review::Replace(_, _, _, before) => {
                col = col.child(preview(before, w, t)).child(preview(
                    &state.local.files[&state.focused],
                    w,
                    t,
                ))
            }
        }
        return col
            .child(
                text(tr(
                    "不带本地路径、历史或附件。长文本仅显示开头。",
                    "No paths, history or attachments. Long previews are shortened.",
                ))
                .size(12.)
                .color(t.kit.text_muted),
            )
            .child(
                h_flex()
                    .gap(8.)
                    .child(link(
                        "vault-cancel",
                        tr("取消", "Cancel"),
                        false,
                        t,
                        e.clone(),
                        |v, _| v.workbench.vault.stage = None,
                    ))
                    .child(button(
                        "vault-confirm",
                        tr("确认复制", "Confirm copy"),
                        true,
                        t,
                        e,
                        apply,
                    )),
            );
    }
    if let Some(next) = &state.scan {
        let changes = state.local.diff(next);
        for (a, b) in changes.moves.iter().take(40) {
            col = col.child(text(format!("{a} → {b}")).size(13.).color(t.kit.accent));
        }
        for (mark, paths) in [
            ("+", &changes.added),
            ("−", &changes.removed),
            ("Δ", &changes.modified),
        ] {
            for path in paths.iter().take(40) {
                col = col.child(
                    text(format!("{mark} {path}"))
                        .size(13.)
                        .color(t.kit.text_primary),
                )
            }
        }
        return col.child(button(
            "accept-scan",
            tr("刷新本地预览，暂不更新云端", "Refresh local preview only"),
            true,
            t,
            e,
            |v, _| {
                let st = &mut v.workbench.vault;
                if let Some(next) = st.scan.take() {
                    st.local.accept_scan(next);
                    st.selected.clear();
                    st.focused.clear();
                    st.page = 0;
                    v.workbench.status.clear();
                }
            },
        ));
    }
    let mut row = h_flex()
        .gap(6.)
        .flex_wrap()
        .child(button(
            "vault-open",
            tr("只读打开目录", "Open folder read-only"),
            true,
            t,
            e.clone(),
            |v, _| {
                v.workbench.request("vault", "open", Value::Null);
            },
        ))
        .child(link(
            "vault-import",
            tr("导入文件或 ZIP", "Files or ZIP"),
            false,
            t,
            e.clone(),
            |v, c| v.go_project("formats", c),
        ));
    if !state.local.files.is_empty() && !cfg!(target_arch = "wasm32") {
        row = row.child(link(
            "vault-scan",
            tr("比较外部修改", "Compare disk changes"),
            false,
            t,
            e.clone(),
            |v, _| {
                v.workbench.request("vault", "scan", Value::Null);
            },
        ));
    }
    col = col
        .child(wrapped_text(
            tr(
                "私人目录不会自动上传，写回需单独确认。",
                "Folders stay private. Writing requires separate approval.",
            ),
            ((w - 16.) / 8.).max(12.) as usize,
            13.,
            t.kit.text_secondary,
            400,
        ))
        .child(row);
    if state.local.files.is_empty() {
        return col;
    }
    col = col.child(input(
        "note-filter",
        tr("搜索笔记路径", "Filter notes by path"),
        t,
        e.clone(),
        win,
        v,
    ));
    let q = v.workbench.value("note-filter").to_lowercase();
    let names = state
        .local
        .files
        .keys()
        .filter(|p| p.to_lowercase().contains(&q))
        .collect::<Vec<_>>();
    let page = state.page.min(names.len().saturating_sub(1) / 15);
    let mut choices = h_flex().gap(8.).items_center().flex_wrap();
    if page > 0 {
        choices = choices.child(link(
            "vault-prev",
            "‹",
            false,
            t,
            e.clone(),
            move |v, _| v.workbench.vault.page = page - 1,
        ))
    }
    if page * 15 + 15 < names.len() {
        choices = choices.child(link(
            "vault-next",
            "›",
            false,
            t,
            e.clone(),
            move |v, _| v.workbench.vault.page = page + 1,
        ))
    }
    if !state.selected.is_empty() {
        choices = choices.child(button(
            "vault-batch",
            &format!(
                "{} · {}",
                tr("预览上传", "Review copy"),
                state.selected.len()
            ),
            true,
            t,
            e.clone(),
            |v, _| {
                let s = &mut v.workbench.vault;
                s.stage = Some(Review::Batch(s.selected.iter().cloned().collect()));
                v.workbench.vault.destination = destination(v);
                v.workbench.scroll = 0.;
            },
        ));
    }
    col = col.child(choices);
    for (i, p) in names.into_iter().skip(page * 15).take(15).enumerate() {
        let name = p.clone();
        let target = p.clone();
        let mut r = h_flex()
            .w_full()
            .gap(6.)
            .px(6.)
            .py(3.)
            .rounded(7.)
            .flex_wrap()
            .items_center()
            .hover(|s| s.bg(t.surface_subtle));
        if !state.local.links.contains_key(p) {
            r = r.child(button(
                &format!("vault-check-{i}"),
                if state.selected.contains(p) {
                    "✓"
                } else {
                    "+"
                },
                state.selected.contains(p),
                t,
                e.clone(),
                move |v, _| {
                    let s = &mut v.workbench.vault.selected;
                    if !s.remove(&name) && s.len() < 25 {
                        s.insert(name.clone());
                    }
                },
            ));
        }
        col = col.child(r.child(crate::icons::file_kind("doc", 16.)).child(link(
            &format!("vault-path-{i}"),
            &short(p, ((w - 102.) / 14.).max(5.) as usize),
            p == &state.focused,
            t,
            e.clone(),
            move |v, _| {
                v.workbench.vault.focused = target.clone();
                v.workbench.vault.line_page = 0;
                v.workbench.vault.anchor = None;
                v.workbench.set("note-title", "");
                v.workbench.set("note-selection", "");
            },
        )));
    }
    if let Some(body) = state.local.files.get(&state.focused) {
        col = col
            .child(select_lines(v, body, w, t, e.clone()))
            .child(input(
                "note-selection",
                tr(
                    "输入原文中的片段，只复制这一段",
                    "Enter an exact excerpt to copy only that text",
                ),
                t,
                e.clone(),
                win,
                v,
            ))
            .child(input(
                "note-title",
                tr("项目片段标题", "Excerpt title"),
                t,
                e.clone(),
                win,
                v,
            ))
            .child(button(
                "vault-excerpt",
                tr("预览提取片段", "Review excerpt"),
                false,
                t,
                e.clone(),
                |v, _| {
                    let body = v.workbench.value("note-selection").trim();
                    let title = v.workbench.value("note-title").trim();
                    let st = &v.workbench.vault;
                    if title.is_empty()
                        || body.is_empty()
                        || !st
                            .local
                            .files
                            .get(&st.focused)
                            .is_some_and(|s| s.contains(body))
                    {
                        status(
                            v,
                            "请填写标题及一段原文",
                            "Enter a title and an exact excerpt",
                        );
                        return;
                    }
                    v.workbench.vault.stage = Some(Review::Fragment(title.into(), body.into()));
                    v.workbench.vault.destination = destination(v);
                    v.workbench.scroll = 0.;
                },
            ));
        if let Some(binding) = state.local.links.get(&state.focused) {
            if let Some(doc) = v.snapshot.doc_contents.iter().find(|c| {
                c.doc_id == binding.id
                    && v.snapshot.docs.iter().any(|d| {
                        d.id == binding.id && d.workspace_id == v.active_workspace_id && !d.trashed
                    })
            }) {
                let id = doc.doc_id;
                let revision = doc.revision;
                let before = doc.markdown.clone();
                let name = state.focused.clone();
                col = col
                    .child(
                        text(tr("上次共同版本", "Last common version"))
                            .size(13.)
                            .weight(600)
                            .color(t.kit.text_secondary),
                    )
                    .child(preview(&binding.base, w, t))
                    .child(
                        text(tr("当前工作区版本", "Current workspace version"))
                            .size(13.)
                            .weight(600)
                            .color(t.kit.text_secondary),
                    )
                    .child(preview(&before, w, t));
                if *body != before {
                    let mut actions = h_flex().gap(6.).flex_wrap().child(button(
                        "vault-use-disk",
                        tr("用磁盘版本更新工作区", "Review disk → workspace"),
                        false,
                        t,
                        e.clone(),
                        move |v, _| {
                            v.workbench.vault.stage =
                                Some(Review::Replace(name.clone(), id, revision, before.clone()));
                            v.workbench.vault.destination = destination(v);
                            v.workbench.scroll = 0.;
                        },
                    ));
                    if !cfg!(target_arch = "wasm32") {
                        actions=actions.child(link("vault-write",tr("将工作区版本写回…","Write workspace to disk…"),false,t,e,move|v,_|{
                            let s=&v.workbench.vault;
                            if let Some(doc)=v.snapshot.doc_contents.iter().find(|c|c.doc_id==id&&c.revision==revision){
                                if let Some(old)=s.local.files.get(&s.focused){
                                    v.workbench.request("vault","write",json!({"path":s.focused,"before":vault::fingerprint(old),"body":doc.markdown}));
                                }
                            }
                        }));
                    }
                    col = col.child(actions);
                }
            }
        }
    }
    col
}
fn select_lines(v: &View, body: &str, w: f32, t: OpenLarkTheme, e: Entity<View>) -> Div {
    let lines = body.split_inclusive('\n').collect::<Vec<_>>();
    let l = v.admin_extras.locale;
    let page = v
        .workbench
        .vault
        .line_page
        .min(lines.len().saturating_sub(1) / 8);
    let mut header = h_flex().items_center().gap(6.).flex_wrap().child(
        text(l.text("按行选取 · 拖动可多选", "Select a line or drag across rows"))
            .size(12.)
            .color(t.kit.text_secondary),
    );
    if page > 0 {
        header = header.child(button(
            "clip-up",
            "‹",
            false,
            t,
            e.clone(),
            move |v, _| v.workbench.vault.line_page = page - 1,
        ));
    }
    if page * 8 + 8 < lines.len() {
        header = header.child(button(
            "clip-down",
            "›",
            false,
            t,
            e.clone(),
            move |v, _| v.workbench.vault.line_page = page + 1,
        ));
    }
    let mut result = v_flex()
        .w_full()
        .p(9.)
        .rounded(8.)
        .bg(t.surface_subtle)
        .gap(3.)
        .child(header);
    for (index, line) in lines.iter().enumerate().skip(page * 8).take(8) {
        let down = e.clone();
        let up = e.clone();
        let content = short(line.trim_end(), (w / 15.).max(15.) as usize);
        result = result.child(
            h_flex()
                .id(format!("clip-row-{index}"))
                .h(25.)
                .w_full()
                .gap(8.)
                .px(6.)
                .items_center()
                .cursor_pointer()
                .rounded(5.)
                .hover(|s| s.bg(t.active_bg))
                .child(
                    text((index + 1).to_string())
                        .size(11.)
                        .color(t.kit.text_muted),
                )
                .child(text(content).size(13.).color(t.kit.text_primary))
                .on_mouse_down(move |_, _, app| {
                    down.update(app, |v, c| {
                        v.workbench.vault.anchor = Some(index);
                        c.notify();
                    });
                    true
                })
                .on_mouse_up(move |_, _, app| {
                    up.update(app, |v, c| {
                        let state = &mut v.workbench.vault;
                        let Some(start) = state.anchor.take() else {
                            return;
                        };
                        let Some(current) = state.local.files.get(&state.focused) else {
                            return;
                        };
                        let value = current
                            .split_inclusive('\n')
                            .skip(index.min(start))
                            .take(index.abs_diff(start) + 1)
                            .collect::<String>();
                        v.workbench.set("note-selection", value.trim_end());
                        c.notify();
                    });
                    true
                }),
        );
    }
    result
}
