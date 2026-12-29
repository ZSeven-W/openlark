use super::*;

fn changed(v: &mut View, c: &mut Ctx, result: Result<(), Error>) {
    match result {
        Ok(()) => {
            v.workbench.status.clear();
            v.project_changed(c)
        }
        Err(err) => failure(v, err),
    }
}

fn undo_button(l: Locale, t: OpenLarkTheme, e: &Handle) -> Div {
    button(
        "ref-undo",
        l.text("撤销上次更新", "Undo last update"),
        false,
        t,
        e.clone(),
        |v, c| match refs::undo(&mut v.snapshot, crate::evidence::timestamp()) {
            Ok(result) => {
                let l = v.admin_extras.locale;
                v.workbench.status = format!(
                    "{} {} · {} {}",
                    l.text("已撤销", "Reverted"),
                    result.reverted,
                    l.text("保留后续修改", "Kept newer edits"),
                    result.kept
                );
                v.project_changed(c)
            }
            Err(err) => failure(v, err),
        },
    )
}

fn go_destination(v: &mut View, c: &mut Ctx, id: u64) {
    let Some(b) = refs::bindings(&v.snapshot)
        .unwrap_or_default()
        .into_iter()
        .find(|b| b.id == id)
    else {
        return;
    };
    let Ok(locator) = b.locator(&v.snapshot) else {
        failure(v, Error::Edited);
        return;
    };
    v.close_project(c);
    v.visit_evidence(b.target.id(), &locator, c);
    match b.target {
        Target::Slide { element, .. } => v.selected_slide_elem_id = Some(element),
        Target::Board { node, .. } => v.selected_board_node_id = Some(node),
        Target::Doc { .. } => {}
    }
}

pub(super) fn go_source(v: &mut View, c: &mut Ctx, id: u64) {
    let Some(b) = refs::bindings(&v.snapshot)
        .unwrap_or_default()
        .into_iter()
        .find(|b| b.id == id)
    else {
        return;
    };
    let read = match b.current(&v.snapshot) {
        Ok(r) => r,
        Err(err) => {
            failure(v, err);
            return;
        }
    };
    let doc = b.source.id();
    v.close_project(c);
    v.visit_evidence(doc, &read.locator, c);
    if let Some(record) = read
        .locator
        .strip_prefix("record:")
        .and_then(|n| n.parse::<u64>().ok())
    {
        let pos = v
            .snapshot
            .bases
            .iter()
            .find(|b| b.doc_id == doc)
            .and_then(|b| b.records.iter().position(|r| r.id == record))
            .unwrap_or(0);
        v.base_mode = crate::app_view::BaseViewMode::Grid;
        v.base_sort_mode = 0;
        v.base_status_filter = None;
        v.selected_base_row = pos;
        v.main_scroll_y = pos.saturating_sub(1) as f32 * 38.;
    }
}

fn buttons(v: &View, t: OpenLarkTheme, e: &Handle, b: &Binding, available: bool) -> Div {
    let l = v.admin_extras.locale;
    let id = b.id;
    let mut actions = row().child(link(
        &format!("ref-open-target-{id}"),
        l.text("查看目标", "Destination"),
        false,
        t,
        e.clone(),
        move |v, c| go_destination(v, c, id),
    ));
    if available {
        actions = actions.child(link(
            &format!("ref-open-source-{id}"),
            l.text("定位来源", "Jump to source"),
            true,
            t,
            e.clone(),
            move |v, c| go_source(v, c, id),
        ));
    }
    actions
}

fn apply(v: &mut View, c: &mut Ctx, selected: &[Change]) {
    match refs::apply(&mut v.snapshot, selected, crate::evidence::timestamp()) {
        Ok(n) => {
            v.workbench.references.skipped.clear();
            v.workbench.status = format!(
                "{} {n}",
                v.admin_extras.locale.text("已更新引用", "Updated links")
            );
            v.workbench.scroll = 0.;
            v.project_changed(c);
        }
        Err(err) => failure(v, err),
    }
}

fn data_diff(c: &Change, t: OpenLarkTheme, w: f32) -> Div {
    let mut body = v_flex().w_full().gap(4.);
    for i in 0..c.old.rows.len().max(c.new.rows.len()) {
        let a = c.old.rows.get(i);
        let b = c.new.rows.get(i);
        if a == b {
            continue;
        }
        let label =
            |line: Option<&Vec<String>>| line.map(|r| r.join(" · ")).unwrap_or_else(|| "—".into());
        let width = if w >= 620. { (w - 60.) / 2. } else { w - 42. };
        let mut cells = if w >= 620. {
            h_flex().w_full().items_start().gap(8.)
        } else {
            v_flex().w_full().gap(5.)
        };
        for (prefix, line, bg, ink) in [
            ("−", a, t.status_rev_bg, t.status_rev_fg),
            ("+", b, t.status_done_bg, t.status_done_fg),
        ] {
            cells = cells.child(
                v_flex()
                    .w(width)
                    .rounded(8.)
                    .p(11.)
                    .gap(5.)
                    .bg(bg)
                    .child(
                        text(format!("{prefix}  #{}", i + 1))
                            .weight(650)
                            .size(12.)
                            .color(ink),
                    )
                    .child(crate::text_wrap::wrapped_text(
                        &label(line),
                        ((width - 24.) / 13.).max(9.) as usize,
                        13.,
                        t.kit.text_primary,
                        500,
                    )),
            );
        }
        body = body.child(cells);
    }
    body
}

pub(super) fn review(
    v: &View,
    t: OpenLarkTheme,
    e: Handle,
    w: f32,
    pending: Result<Vec<Change>, Error>,
) -> Div {
    let l = v.admin_extras.locale;
    let (Ok(pending), Ok(links)) = (pending, refs::bindings(&v.snapshot)) else {
        return panel(t).child(hint(
            l.text("引用索引无法读取", "Invalid reference index"),
            t,
            w,
        ));
    };
    let mut body = v_flex().w_full().gap(10.);
    let skipped = &v.workbench.references.skipped;
    let selected: Vec<_> = pending
        .iter()
        .filter(|c| !skipped.contains(&c.target))
        .cloned()
        .collect();
    let mut actions = row();
    if !selected.is_empty() {
        actions = actions.child(button(
            "ref-apply",
            &format!(
                "{} ({})",
                l.text("采纳选中项", "Accept selected"),
                selected.len()
            ),
            true,
            t,
            e.clone(),
            move |v, c| apply(v, c, &selected),
        ));
    }
    if refs::can_undo(&v.snapshot) {
        actions = actions.child(undo_button(l, t, &e))
    }
    body = body.child(actions);
    if pending.is_empty() {
        body = body.child(empty(
            t,
            l.text("当前没有待采纳的变更", "No pending changes"),
            l.text(
                "来源更新后，可在这里逐项核对。固定版本会保留原值。",
                "Review updates here when a source changes. Frozen versions keep their values.",
            ),
            w,
            true,
        ));
    }
    let docs = pending.iter().map(|c| c.target).collect::<BTreeSet<_>>();
    for doc in docs {
        let name = project::path(&v.snapshot, doc);
        let owner = v
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == doc)
            .map(|d| d.creator_name.as_str())
            .unwrap_or_default();
        let omitted = skipped.contains(&doc);
        let changes: Vec<_> = pending
            .iter()
            .filter(|c| c.target == doc)
            .cloned()
            .collect();
        let mut item = panel(t).child(heading(
            &format!("{} · {}", compact(&name, 23), compact(owner, 15)),
            t,
        ));
        for c in &changes {
            let Some(b) = links.iter().find(|b| b.id == c.id) else {
                continue;
            };
            let name = target_name(&v.snapshot, l, b);
            item = item
                .child(hint(
                    &format!(
                        "{name} · {} · v{} → v{}",
                        kind_title(l, b.display),
                        c.old.revision,
                        c.new.revision
                    ),
                    t,
                    w,
                ))
                .child(hint(&source_name(&v.snapshot, l, &b.source), t, w))
                .child(data_diff(c, t, w))
                .child(buttons(v, t, &e, b, true));
        }
        let mut controls = row().child(button(
            &format!("ref-skip-{doc}"),
            if omitted {
                l.text("重新选中", "Include")
            } else {
                l.text("跳过这个文件", "Skip file")
            },
            false,
            t,
            e.clone(),
            move |v, _| {
                let set = &mut v.workbench.references.skipped;
                if !set.remove(&doc) {
                    set.insert(doc);
                }
            },
        ));
        if !omitted {
            controls = controls.child(button(
                &format!("ref-only-{doc}"),
                l.text("仅更新这个文件", "Accept only this file"),
                false,
                t,
                e.clone(),
                move |v, c| apply(v, c, &changes),
            ))
        }
        body = body.child(item.child(controls));
    }
    for b in links
        .iter()
        .filter(|b| b.revoked() || b.current(&v.snapshot).is_err())
    {
        body = body.child(
            panel(t)
                .child(hint(&target_name(&v.snapshot, l, b), t, w))
                .child(hint(
                    l.text(
                        "来源已移除或不可访问，已停止更新。",
                        "Source unavailable or revoked. Updates stopped.",
                    ),
                    t,
                    w,
                ))
                .child(buttons(v, t, &e, b, false)),
        );
    }
    body
}

fn history(v: &View, t: OpenLarkTheme, e: &Handle, b: &Binding, w: f32) -> Div {
    let l = v.admin_extras.locale;
    let mut body = v_flex().w_full().gap(7.);
    for (i, h) in b.history.iter().enumerate().rev() {
        let op = match h.operation {
            Operation::Linked => l.text("创建", "Linked"),
            Operation::Accepted => l.text("采纳", "Reviewed"),
            Operation::Undone => l.text("撤销", "Undone"),
            Operation::Restored => l.text("固定", "Pinned"),
            Operation::Followed => l.text("自动更新", "Followed"),
        };
        let when = if h.time == 0 {
            None
        } else {
            chrono::DateTime::from_timestamp_millis(h.time as i64)
        }
        .map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_default();
        let detail = format!("v{} · {} · {op}  {when}", h.value.revision, h.actor);
        let mut line = v_flex()
            .w_full()
            .gap(4.)
            .rounded(8.)
            .p(10.)
            .bg(t.sidebar_bg)
            .child(hint(&detail, t, w - 22.))
            .child(hint(&h.value.summary(), t, w - 22.));
        if h.value != b.accepted {
            let rev = h.clone();
            let id = b.id;
            line = line.child(row().child(button(
                &format!("ref-pin-{id}-{i}"),
                l.text("固定到此版本", "Pin this revision"),
                false,
                t,
                e.clone(),
                move |v, c| {
                    let r =
                        refs::freeze_at(&mut v.snapshot, id, &rev, crate::evidence::timestamp());
                    changed(v, c, r)
                },
            )));
        }
        body = body.child(line)
    }
    body
}

pub(super) fn library(v: &View, t: OpenLarkTheme, e: Handle, w: f32, win: &Window) -> Div {
    let l = v.admin_extras.locale;
    let Ok(links) = refs::bindings(&v.snapshot) else {
        return panel(t).child(hint(
            l.text("引用索引无法读取", "Invalid reference index"),
            t,
            w,
        ));
    };
    let mut body = v_flex().w_full().gap(12.);
    let mut top = row();
    if refs::can_undo(&v.snapshot) {
        top = top.child(undo_button(l, t, &e))
    }
    let search = "references-library-search";
    let query = v.workbench.value(search).trim().to_lowercase();
    let mut visible = links
        .iter()
        .rev()
        .filter(|b| {
            query.is_empty()
                || target_name(&v.snapshot, l, b)
                    .to_lowercase()
                    .contains(&query)
                || (b.current(&v.snapshot).is_ok()
                    && source_name(&v.snapshot, l, &b.source)
                        .to_lowercase()
                        .contains(&query))
        })
        .collect::<Vec<_>>();
    if let Some(id) = v.workbench.references.history {
        visible.sort_by_key(|b| b.id != id);
    }
    let pages = visible.len().div_ceil(12).max(1);
    let page = v.workbench.references.page.min(pages - 1);
    if pages > 1 {
        top = top
            .child(button(
                "ref-prev-list",
                "‹",
                false,
                t,
                e.clone(),
                move |v, _| v.workbench.references.page = (page + pages - 1) % pages,
            ))
            .child(
                text(format!("{} / {pages}", page + 1))
                    .size(12.)
                    .color(t.kit.text_secondary),
            )
            .child(button(
                "ref-next-list",
                "›",
                false,
                t,
                e.clone(),
                move |v, _| v.workbench.references.page = (page + 1) % pages,
            ));
    }
    body = body
        .child(input(
            search,
            l.text("按来源或目标搜索", "Search by source or destination"),
            t,
            e.clone(),
            win,
            v,
        ))
        .child(top);
    if visible.is_empty() {
        return body.child(panel(t).child(hint(
            l.text(
                "尚无匹配的引用。可在“插入引用”中选择表格数据。",
                "No matching links. Choose spreadsheet or base data under New link.",
            ),
            t,
            w,
        )));
    }
    for b in visible.into_iter().skip(page * 12).take(12) {
        let id = b.id;
        let selected = v.workbench.references.history == Some(id);
        let current = b.current(&v.snapshot);
        let readable = current.is_ok();
        let dest = target_name(&v.snapshot, l, b);
        let mut item = panel(t)
            .child(
                row()
                    .child(crate::icons::link(17., t.kit.accent))
                    .child(heading(kind_title(l, b.display), t)),
            )
            .child(hint(&dest, t, w));
        if let Ok(r) = &current {
            item = item.child(hint(
                &format!(
                    "{}  ·  {} v{}  ·  {} v{}",
                    source_name(&v.snapshot, l, &b.source),
                    l.text("来源", "Source"),
                    r.revision,
                    l.text("已采纳", "Applied"),
                    b.accepted.revision
                ),
                t,
                w,
            ));
        } else {
            item = item.child(hint(
                l.text(
                    "访问已停止，保留目标中写入的内容",
                    "Access stopped. Inserted values remain in the destination.",
                ),
                t,
                w,
            ))
        }
        let mut open = buttons(v, t, &e, b, readable);
        if readable {
            let value = b.accepted.summary();
            item = item.child(heading(
                &compact(&value, ((w - 64.) / 14.).max(8.) as usize),
                t,
            ));
            let mut modes = row();
            for m in [Mode::Review, Mode::Follow, Mode::Frozen] {
                modes = modes.child(button(
                    &format!("ref-{id}-mode-{m:?}"),
                    mode_title(l, m),
                    m == b.mode,
                    t,
                    e.clone(),
                    move |v, c| {
                        let r = refs::set_mode(&mut v.snapshot, id, m);
                        changed(v, c, r)
                    },
                ));
            }
            item = item.child(modes);
            open = open.child(button(
                &format!("ref-history-{id}"),
                l.text("修改记录", "History"),
                selected,
                t,
                e.clone(),
                move |v, _| v.workbench.references.history = (!selected).then_some(id),
            ));
        }
        item = item.child(open);
        if selected && readable {
            item = item.child(history(v, t, &e, b, w))
        }
        let mut access = row();
        if b.revoked() || readable {
            let enable = b.revoked();
            access = access.child(button(
                &format!("ref-access-{id}"),
                if enable {
                    l.text("重新授权", "Re-authorize")
                } else {
                    l.text("停用来源访问", "Revoke access")
                },
                false,
                t,
                e.clone(),
                move |v, c| {
                    let r = refs::grant(&mut v.snapshot, id, enable);
                    changed(v, c, r)
                },
            ));
        }
        access = access.child(button(
            &format!("ref-unlink-{id}"),
            l.text("转为静态内容", "Detach values"),
            false,
            t,
            e.clone(),
            move |v, c| {
                let r = refs::unlink(&mut v.snapshot, id);
                changed(v, c, r)
            },
        ));
        body = body.child(item.child(access));
    }
    body
}
