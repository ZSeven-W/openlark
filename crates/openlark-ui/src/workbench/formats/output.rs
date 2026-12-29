use super::*;

fn generate(v: &OpenLarkAppView) -> Result<formats::ExportReport, String> {
    let s = &v.workbench.formats;
    formats::export_with_report(
        &v.snapshot,
        &s.ids.iter().copied().collect::<Vec<_>>(),
        &ExportOptions {
            office: s.office,
            attachments: s.attachments.iter().cloned().collect(),
        },
    )
}

fn review(v: &mut OpenLarkAppView, _: &mut Context<OpenLarkAppView>) {
    match generate(v) {
        Ok(r) => {
            v.workbench.formats.report = Some(r);
            v.workbench.status.clear();
        }
        Err(msg) => {
            v.workbench.status = msg;
            v.workbench.formats.report = None;
        }
    }
}

fn download(v: &mut OpenLarkAppView, _: &mut Context<OpenLarkAppView>) {
    let Some(last) = v.workbench.formats.report.take() else {
        return;
    };
    match generate(v) {
        Ok(out) if out.bytes == last.bytes => {
            if !v.workbench.request(
                "formats",
                "save",
                json!({"data":STANDARD.encode(out.bytes)}),
            ) {
                v.workbench.status = label(
                    v,
                    "请等待上一个任务完成",
                    "Wait for the current task to finish",
                )
                .into();
            }
        }
        Ok(out) => {
            v.workbench.formats.report = Some(out);
            v.workbench.status = label(
                v,
                "内容有变更，请重新核对",
                "Content changed. Review the updated list.",
            )
            .into();
        }
        Err(msg) => v.workbench.status = msg,
    }
}

pub(super) fn render(
    v: &OpenLarkAppView,
    t: OpenLarkTheme,
    e: Entity<OpenLarkAppView>,
    _width: f32,
    win: &Window,
) -> Div {
    let state = &v.workbench.formats;
    let tr = |cn, en| label(v, cn, en);
    let mut root = v_flex().w_full().min_w(0.).gap(16.);
    if let Some(report) = &state.report {
        let mut card = panel(t)
            .child(title(
                format!(
                    "{} {} · {}",
                    tr("文件清单", "Files"),
                    report.names.len(),
                    bytes(report.bytes.len() as u64)
                ),
                t,
            ))
            .child(small(
                tr(
                    "普通导出不包含旧版、回收站、评论或登录凭据。",
                    "No history, deleted files, comments or sign-in credentials.",
                ),
                t,
            ))
            .child(
                bar()
                    .child(button(
                        "formats-save",
                        tr("保存 ZIP", "Save ZIP"),
                        true,
                        t,
                        e.clone(),
                        download,
                    ))
                    .child(link(
                        "formats-edit-selection",
                        tr("调整选择", "Change selection"),
                        false,
                        t,
                        e.clone(),
                        |v, _| {
                            v.workbench.formats.report = None;
                            v.workbench.formats.offset = 0;
                        },
                    )),
            );
        for msg in report.warnings.iter().take(12) {
            card = card.child(small(format!("• {msg}"), t));
        }
        if report.warnings.len() > 12 {
            card = card.child(small(
                format!(
                    "{} {}",
                    report.warnings.len(),
                    tr("条提示，完整清单附在 ZIP 内", "notices in the ZIP report")
                ),
                t,
            ));
        }
        card = card.child(pages(v, t, e.clone(), report.names.len()));
        for name in report.names.iter().skip(state.offset).take(PAGE) {
            card = card.child(small(name, t));
        }
        return root.child(card);
    }
    let filter = v.workbench.value("formats-search").trim().to_lowercase();
    let docs = v
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.workspace_id == v.active_workspace_id)
        .filter_map(|d| {
            let path = project::path(&v.snapshot, d.id);
            (!path.is_empty() && path.to_lowercase().contains(&filter)).then_some((
                Some(d.id),
                path,
                d.kind.clone(),
            ))
        });
    let assets = formats::attachments(&v.snapshot)
        .into_iter()
        .filter(|s| s.to_lowercase().contains(&filter))
        .map(|path| (None, path, "attachment".to_string()));
    let mut items: Vec<_> = docs.chain(assets).collect();
    items.sort_by(|a, b| a.1.cmp(&b.1));
    let office = state.office;
    let count = state.ids.len() + state.attachments.len();
    let mut actions = bar()
        .child(button(
            "formats-office",
            tr("附加 DOCX / XLSX", "Include DOCX / XLSX"),
            office,
            t,
            e.clone(),
            move |v, _| v.workbench.formats.office = !office,
        ))
        .child(link(
            "formats-reset-selection",
            tr("清空选择", "Clear selection"),
            false,
            t,
            e.clone(),
            |v, _| {
                let s = &mut v.workbench.formats;
                s.ids.clear();
                s.attachments.clear();
                s.offset = 0;
            },
        ));
    if count > 0 {
        actions = actions.child(button(
            "formats-review",
            &format!("{} · {count}", tr("检查导出清单", "Review ZIP")),
            true,
            t,
            e.clone(),
            |v, c| {
                v.workbench.formats.offset = 0;
                review(v, c);
            },
        ));
    }
    root=root.child(panel(t)
        .child(h_flex().items_center().gap(9.)
            .child(crate::icons::folder_color(22.))
            .child(div().flex_1().min_w(0.).child(title(tr("以目录结构导出当前版本","Export current versions in folders"),t))))
        .child(small(tr("选择文件夹将包含其子项。文档会带上当前引用的导入附件。","Folders include descendants. Linked imported assets travel with their notes."),t))
        .child(small(tr("独立云附件请从「云空间附件」下载，完整迁移请使用数据迁移。","Download independent cloud files in Attachments, or use migration for a full archive."),t))
        .child(input("formats-search",tr("按标题或路径筛选","Filter by title or folder"),t,e.clone(),win,v))
        .child(actions));
    if items.is_empty() {
        return root.child(small(tr("没有匹配的项目", "No matching items"), t));
    }
    let start = state.offset.min((items.len() - 1) / PAGE * PAGE);
    let mut files = panel(t).p(8.).gap(2.);
    if items.len() > PAGE {
        files = files.child(pages(v, t, e.clone(), items.len()));
    }
    for (i, (id, path, kind)) in items.into_iter().enumerate().skip(start).take(PAGE) {
        let selected = if let Some(id) = id {
            state.ids.contains(&id)
        } else {
            state.attachments.contains(&path)
        };
        let display = path.clone();
        let mut row = h_flex()
            .w_full()
            .min_w(0.)
            .gap(10.)
            .px(8.)
            .py(7.)
            .rounded(8.)
            .items_center()
            .when(selected, |d| d.bg(t.active_bg))
            .hover(|d| d.bg(t.surface_subtle))
            .child(crate::icons::file_kind(&kind, 20.))
            .child(link(
                &format!("formats-export-{i}"),
                if selected {
                    tr("已选择", "Selected")
                } else {
                    tr("选择", "Select")
                },
                selected,
                t,
                e.clone(),
                move |v, _| {
                    let state = &mut v.workbench.formats;
                    if let Some(id) = id {
                        if !state.ids.remove(&id) {
                            state.ids.insert(id);
                        }
                    } else if !state.attachments.remove(&path) {
                        state.attachments.insert(path.clone());
                    }
                },
            ));
        row = row.child(
            v_flex()
                .flex_1()
                .min_w(0.)
                .child(title(display, t))
                .child(small(kind, t)),
        );
        files = files.child(row);
    }
    root.child(files)
}
