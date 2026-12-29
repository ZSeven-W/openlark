use super::{controls::*, *};
use crate::{icons, text_wrap::wrapped_text};
use openlark_core::{discovery, project};

fn preview(
    v: &OpenLarkAppView,
    id: u64,
    w: f32,
    t: OpenLarkTheme,
    e: Entity<OpenLarkAppView>,
) -> Div {
    let s = &v.snapshot;
    let mut panel = v_flex()
        .flex_1()
        .min_w(0.)
        .p(16.)
        .gap(12.)
        .bg(t.surface_card)
        .border_1()
        .border_color(t.kit.border)
        .rounded(12.);
    if !s
        .docs
        .iter()
        .any(|d| d.id == id && d.workspace_id == v.active_workspace_id && !d.trashed)
        || project::path(s, id).is_empty()
    {
        return panel.child(
            text(
                v.admin_extras
                    .locale
                    .text("选择文档以分屏查看", "Choose a document to compare"),
            )
            .size(13.)
            .color(t.kit.text_muted),
        );
    }
    let title = project::path(s, id);
    panel = panel.child(
        h_flex()
            .w_full()
            .justify_between()
            .items_center()
            .gap(10.)
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .child(text(title).size(14.).weight(600).color(t.kit.text_primary)),
            )
            .child(link(
                &format!("source-open-{id}"),
                v.admin_extras.locale.text("打开", "Open"),
                false,
                t,
                e,
                move |v, c| {
                    v.close_project(c);
                    v.open_doc(id, c);
                },
            )),
    );
    if let Some(note) = s.doc_contents.iter().find(|n| n.doc_id == id) {
        panel = panel.child(wrapped_text(
            &note.markdown.chars().take(2500).collect::<String>(),
            (w / 7.5).max(15.) as usize,
            13.,
            t.kit.text_primary,
            400,
        ))
    }
    panel
}
pub(super) fn render(
    v: &OpenLarkAppView,
    t: OpenLarkTheme,
    e: Entity<OpenLarkAppView>,
    w: f32,
    win: &Window,
) -> Div {
    let k = t.kit;
    let l = v.admin_extras.locale;
    let tr = |a: &'static str, b: &'static str| l.text(a, b);
    let needle = v.workbench.value("project-search").trim();
    let value = needle.to_lowercase();
    let mut actions = h_flex().w_full().flex_wrap().gap(10.).items_center();
    for &(key, zh, en) in SECTIONS.iter().skip(1) {
        if !value.is_empty()
            && (zh.contains(&value) || en.to_lowercase().contains(&value) || key.contains(&value))
        {
            actions = actions.child(link(
                &format!("jump-{key}"),
                tr(zh, en),
                false,
                t,
                e.clone(),
                move |v, c| v.go_project(key, c),
            ));
        }
    }
    let search_box = v_flex()
        .gap(12.)
        .p(16.)
        .w_full()
        .min_w(0.)
        .bg(t.surface_card)
        .border_1()
        .border_color(t.callout_border)
        .rounded(12.)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(10.)
                .child(icons::search(20., k.text_secondary))
                .child(div().flex_1().min_w(0.).child(input(
                    "project-search",
                    tr(
                        "搜索命令、文件、标题或正文…",
                        "Find a command, file, heading or text…",
                    ),
                    t,
                    e.clone(),
                    win,
                    v,
                ))),
        )
        .when(value.is_empty(), |d| {
            d.child(
                h_flex()
                    .w_full()
                    .items_center()
                    .flex_wrap()
                    .gap(10.)
                    .child(
                        h_flex()
                            .items_center()
                            .gap(2.)
                            .child(icons::edit(16., k.accent))
                            .child(link(
                                "shortcut-daily",
                                tr("打开今日日记", "Today’s note"),
                                true,
                                t,
                                e.clone(),
                                |v, c| {
                                    v.workbench.set("journal-date", project::today());
                                    super::vault::journal(v, c, true);
                                },
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(2.)
                            .child(icons::upload_tray(16., k.text_secondary))
                            .child(link(
                                "shortcut-import",
                                tr("导入文件夹或 ZIP", "Import folder or ZIP"),
                                false,
                                t,
                                e.clone(),
                                |v, c| v.go_project("formats", c),
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap(2.)
                            .child(icons::link(16., k.text_secondary))
                            .child(link(
                                "shortcut-review",
                                tr("审阅跨文件更新", "Review linked changes"),
                                false,
                                t,
                                e.clone(),
                                |v, c| v.go_project("references", c),
                            )),
                    )
                    .child(div().flex_1().min_w(0.))
                    .child(
                        text(tr(
                            "⌘ / Ctrl + Shift + J　快速收集",
                            "⌘ / Ctrl + Shift + J　Quick capture",
                        ))
                        .size(12.)
                        .color(k.text_secondary),
                    ),
            )
        })
        .when(!value.is_empty(), |d| d.child(actions));
    let mut col = v_flex().w_full().min_w(0.).gap(16.).child(search_box);
    let saved = format!("layout/{}", v.active_workspace_id);
    let slots = &v.workbench.pair;
    let mut options = h_flex().gap(6.).items_center().flex_wrap();
    if slots.iter().any(|x| *x != 0) {
        let key = saved.clone();
        options = options.child(link(
            "layout-save",
            tr("保存分屏布局", "Save split layout"),
            false,
            t,
            e.clone(),
            move |v, c| {
                v.snapshot
                    .projects
                    .insert(key.clone(), serde_json::json!(v.workbench.pair));
                v.workbench.status = v
                    .admin_extras
                    .locale
                    .text("已保存当前项目布局", "Layout saved")
                    .into();
                v.project_changed(c);
            },
        ));
        options = options.child(link(
            "layout-close",
            tr("收起", "Hide"),
            false,
            t,
            e.clone(),
            |v, _| v.workbench.pair = [0, 0],
        ));
    }
    if let Some(pair) = v
        .snapshot
        .projects
        .get(&saved)
        .and_then(|s| serde_json::from_value::<[u64; 2]>(s.clone()).ok())
    {
        options = options.child(link(
            "layout-restore",
            tr("恢复布局", "Restore layout"),
            false,
            t,
            e.clone(),
            move |v, _| v.workbench.pair = pair,
        ));
    }
    if *slots != [0, 0] || v.snapshot.projects.contains_key(&saved) {
        col = col.child(options);
    }
    if *slots != [0, 0] {
        let each = if w > 580. { w / 2. - 36. } else { w - 36. };
        col = col.child(
            if w > 580. { h_flex() } else { v_flex() }
                .w_full()
                .gap(8.)
                .child(preview(v, slots[0], each, t, e.clone()))
                .child(preview(v, slots[1], each, t, e.clone())),
        );
    }
    let mut entries: Vec<(u64, String, String)> = Vec::new();
    if !needle.is_empty() {
        for d in v
            .snapshot
            .doc_contents
            .iter()
            .filter(|d| d.markdown.contains('#'))
        {
            for (i, line) in d.markdown.lines().enumerate() {
                if entries.len() >= 12 {
                    break;
                }
                if line.starts_with('#') && line.to_lowercase().contains(&value) {
                    entries.push((d.doc_id, format!("line:{}", i + 1), line.to_string()));
                }
            }
        }
        entries.extend(
            discovery::search(&v.snapshot, needle, false, 20)
                .into_iter()
                .map(|h| (h.doc_id, h.locator, h.snippet)),
        );
    } else {
        let mut docs = v
            .snapshot
            .docs
            .iter()
            .filter(|d| !d.trashed && d.workspace_id == v.active_workspace_id && d.kind != "folder")
            .collect::<Vec<_>>();
        docs.sort_by_key(|d| {
            (
                !d.pinned,
                std::cmp::Reverse(v.snapshot.visits.get(&d.id).copied()),
            )
        });
        entries.extend(docs.into_iter().take(36).map(|d| {
            (
                d.id,
                String::new(),
                crate::i18n::doc_kind_label(l, &d.kind).into(),
            )
        }));
    }
    let mut results = v_flex()
        .w_full()
        .min_w(0.)
        .bg(t.surface_card)
        .border_1()
        .border_color(k.border)
        .rounded(12.)
        .overflow_hidden()
        .child(
            h_flex()
                .px(16.)
                .h(48.)
                .items_center()
                .gap(9.)
                .child(icons::list_view(17., k.text_secondary))
                .child(
                    text(if needle.is_empty() {
                        tr("工作区文件", "Workspace files")
                    } else {
                        tr("搜索结果", "Results")
                    })
                    .size(15.)
                    .weight(650)
                    .color(k.text_primary),
                ),
        );
    let mut displayed = 0;
    for (index, (id, locator, snippet)) in entries.into_iter().enumerate() {
        let Some(d) = v
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == id && !d.trashed && d.workspace_id == v.active_workspace_id)
        else {
            continue;
        };
        let path = project::path(&v.snapshot, id);
        if path.is_empty() {
            continue;
        }
        let click = e.clone();
        let mut row = h_flex()
            .items_center()
            .gap(10.)
            .w_full()
            .flex_wrap()
            .px(16.)
            .py(11.)
            .hover(|s| s.bg(t.surface_subtle))
            .child(crate::icons::file_kind(&d.kind, 22.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(112.)
                    .gap(3.)
                    .overflow_hidden()
                    .cursor_pointer()
                    .child(text(path).size(14.).weight(600).color(k.text_primary))
                    .child(
                        text(
                            snippet
                                .lines()
                                .next()
                                .unwrap_or("")
                                .chars()
                                .take(74)
                                .collect::<String>(),
                        )
                        .size(12.)
                        .color(k.text_muted),
                    )
                    .on_click(move |_, _, app| {
                        click.update(app, |v, c| {
                            v.close_project(c);
                            v.visit_evidence(id, &locator, c)
                        })
                    }),
            );
        if d.kind == "doc" {
            for (slot, label) in [(0, tr("左栏", "Left")), (1, tr("右栏", "Right"))] {
                row = row.child(link(
                    &format!("layout-{index}-{slot}"),
                    label,
                    slots[slot] == id,
                    t,
                    e.clone(),
                    move |v, _| {
                        v.workbench.pair[slot] = id;
                        if v.workbench.pair[1 - slot] == id {
                            v.workbench.pair[1 - slot] = 0
                        }
                        v.workbench.scroll = 0.;
                    },
                ));
            }
        }
        row = row.child(link(
            &format!("pin-{index}"),
            if d.pinned {
                tr("取消置顶", "Unpin")
            } else {
                tr("置顶", "Pin")
            },
            false,
            t,
            e.clone(),
            move |v, c| {
                if let Some(d) = v.snapshot.docs.iter_mut().find(|d| d.id == id) {
                    d.pinned = !d.pinned;
                    v.project_changed(c)
                }
            },
        ));
        results = results
            .child(div().w_full().h(1.).bg(t.border_subtle))
            .child(row);
        displayed += 1;
    }
    if displayed == 0 {
        results = results.child(
            v_flex()
                .items_center()
                .py(34.)
                .gap(10.)
                .child(icons::inbox(32., k.text_muted))
                .child(
                    text(if needle.is_empty() {
                        tr("还没有文档", "No documents yet")
                    } else {
                        tr("没有匹配的项目", "No matching items")
                    })
                    .size(14.)
                    .color(k.text_secondary),
                ),
        );
    }
    col.child(results)
}
