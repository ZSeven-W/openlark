//! One import/export panel shared by the Web and desktop hosts.
use super::{
    controls::{button, input, link, tab},
    OpenLarkAppView, OpenLarkTheme,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use jian_ui::prelude::*;
use openlark_core::{
    formats::{self, ExportOptions, ImportOptions, ImportPlan, SourceFile},
    project,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

mod output;
mod picture;
mod preview;
pub(crate) use picture::picture;

#[derive(Default)]
pub struct State {
    options: ImportOptions,
    sources: Vec<SourceFile>,
    errors: Vec<String>,
    plan: Option<ImportPlan>,
    pending: Option<formats::PreviewTask>,
    offset: usize,
    column_offset: usize,
    export: bool,
    office: bool,
    ids: BTreeSet<u64>,
    attachments: BTreeSet<String>,
    report: Option<formats::ExportReport>,
    undo: bool,
}

fn label(view: &OpenLarkAppView, cn: &'static str, en: &'static str) -> &'static str {
    view.admin_extras.locale.text(cn, en)
}

fn small(value: impl Into<String>, t: OpenLarkTheme) -> Div {
    div()
        .w_full()
        .overflow_hidden()
        .child(text(value.into()).size(12.5).color(t.kit.text_secondary))
}

fn title(value: impl Into<String>, t: OpenLarkTheme) -> Div {
    div().w_full().overflow_hidden().child(
        text(value.into())
            .size(15.)
            .weight(650)
            .color(t.kit.text_primary),
    )
}

fn panel(t: OpenLarkTheme) -> Div {
    v_flex()
        .w_full()
        .min_w(0.)
        .flex_shrink_0()
        .p(16.)
        .gap(12.)
        .rounded(12.)
        .bg(t.surface_card)
        .border_1()
        .border_color(t.kit.border)
}

fn bar() -> Div {
    h_flex()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .items_center()
        .gap(9.)
}

fn bytes(size: u64) -> String {
    if size >= 1_048_576 {
        format!("{:.2} MiB", size as f64 / 1_048_576.)
    } else if size >= 1024 {
        format!("{:.1} KiB", size as f64 / 1024.)
    } else {
        format!("{size} B")
    }
}

fn refresh(v: &mut OpenLarkAppView) {
    #[cfg(target_arch = "wasm32")]
    let remaining = v.workbench.remaining;
    #[cfg(not(target_arch = "wasm32"))]
    let remaining = (v.hosted.limit != 0).then(|| v.hosted.limit.saturating_sub(v.hosted.used));
    let state = &mut v.workbench.formats;
    state.options.remaining_bytes = remaining;
    match formats::PreviewTask::new(state.sources.clone(), &state.options) {
        Ok(task) => state.pending = Some(task),
        Err(error) => {
            state.pending = None;
            state.plan = None;
            v.workbench.status = error;
        }
    }
}

pub fn poll(v: &mut OpenLarkAppView, cx: &mut Context<OpenLarkAppView>) -> bool {
    let state = &mut v.workbench.formats;
    let Some(task) = state.pending.as_mut() else {
        return false;
    };
    if !task.advance() {
        cx.notify();
        return true;
    }
    let Some(task) = state.pending.take() else {
        return false;
    };
    let mut selection = std::collections::BTreeMap::new();
    if let Some(plan) = &state.plan {
        for r in &plan.rows {
            if r.available() {
                selection.insert((r.path.clone(), r.digest.clone()), r.selected);
            }
        }
    }
    match task.finish(&v.snapshot) {
        Ok(mut plan) => {
            for r in &mut plan.rows {
                if let Some(selected) = selection.get(&(r.path.clone(), r.digest.clone())) {
                    r.selected = *selected && r.available();
                }
            }
            state.plan = Some(plan);
        }
        Err(error) => {
            state.plan = None;
            v.workbench.status = error;
        }
    }
    cx.notify();
    true
}

pub fn finish(
    v: &mut OpenLarkAppView,
    op: &str,
    result: Result<Value, String>,
    cx: &mut Context<OpenLarkAppView>,
) {
    let mut data = match result {
        Ok(output) => output,
        Err(reason) => {
            v.workbench.status = reason;
            cx.notify();
            return;
        }
    };
    if op == "save" {
        if data["saved"].as_bool() == Some(true) {
            v.workbench.formats.report = None;
            v.workbench.status = label(v, "已导出所选内容", "Selected content exported").into();
        }
    } else if matches!(op, "files" | "folder" | "drop") {
        let files = serde_json::from_value::<Vec<SourceFile>>(data["files"].take());
        let errors =
            serde_json::from_value::<Vec<String>>(data["errors"].take()).unwrap_or_default();
        match files {
            Ok(sources) if !sources.is_empty() || !errors.is_empty() => {
                if op == "drop" {
                    v.go_project("formats", cx);
                }
                v.workbench.formats = State {
                    sources,
                    errors,
                    ..State::default()
                };
                refresh(v);
            }
            Ok(_) => (),
            Err(_) => {
                v.workbench.status = label(v, "无法读取这批文件", "Cannot open this batch").into()
            }
        }
    }
    cx.notify();
}

fn apply(v: &mut OpenLarkAppView, cx: &mut Context<OpenLarkAppView>) {
    let Some(plan) = &v.workbench.formats.plan else {
        return;
    };
    let workspace = v.active_workspace_id;
    match plan.apply(&mut v.snapshot, workspace, &project::today()) {
        Err(e) => v.workbench.status = e,
        Ok(receipt) => {
            refresh(v);
            v.workbench.status = format!(
                "{} · {}",
                label(v, "导入完成", "Import complete"),
                receipt.count
            );
            v.project_changed(cx);
        }
    }
}

fn undo(v: &mut OpenLarkAppView, cx: &mut Context<OpenLarkAppView>) {
    v.workbench.formats.undo = false;
    let Some(receipt) = formats::last_receipt(&v.snapshot) else {
        return;
    };
    match receipt.undo(&mut v.snapshot) {
        Err(e) => v.workbench.status = e,
        Ok(kept) => {
            v.workbench.formats = State::default();
            v.workbench.status = format!(
                "{} · {} {kept}",
                label(v, "已撤销", "Undone"),
                label(
                    v,
                    "保留已更改或被引用的项目",
                    "Changed or referenced items kept"
                )
            );
            v.project_changed(cx);
        }
    }
}

pub fn render(
    v: &OpenLarkAppView,
    t: OpenLarkTheme,
    e: Entity<OpenLarkAppView>,
    width: f32,
    window: &Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let tr = |cn, en| label(v, cn, en);
    let up = &v.workbench.formats;
    let tabs = bar()
        .gap(12.)
        .child(tab(
            "formats-import",
            tr("导入资料", "Import"),
            !up.export,
            t,
            e.clone(),
            |v, _| {
                let state = &mut v.workbench.formats;
                state.export = false;
                state.report = None;
                state.offset = 0;
                v.workbench.status.clear();
            },
        ))
        .child(tab(
            "formats-export",
            tr("导出所选内容", "Export selected"),
            up.export,
            t,
            e.clone(),
            |v, _| {
                let state = &mut v.workbench.formats;
                state.export = true;
                state.offset = 0;
                state.undo = false;
                v.workbench.status.clear();
            },
        ));
    let mut root = v_flex().w_full().gap(16.).child(
        v_flex()
            .w_full()
            .child(tabs)
            .child(div().w_full().h(1.).bg(t.kit.border)),
    );
    if up.export {
        return root.child(output::render(v, t, e, width, window));
    }
    if let Some(task) = &up.pending {
        let (done, total, path) = task.progress();
        let progress = done as f32 / total.max(1) as f32;
        return root.child(
            panel(t)
                .child(title(
                    format!("{}　{done} / {total}", tr("正在预检", "Checking files")),
                    t,
                ))
                .child(
                    div().w_full().h(5.).rounded(3.).bg(t.sidebar_bg).child(
                        div()
                            .w((width - 34.).max(0.) * progress)
                            .h(5.)
                            .rounded(3.)
                            .bg(t.kit.accent),
                    ),
                )
                .child(small(path, t))
                .child(bar().child(link(
                    "formats-stop",
                    tr("取消预检", "Cancel"),
                    false,
                    t,
                    e,
                    |v, _| {
                        v.workbench.formats = State::default();
                        v.workbench.status.clear();
                    },
                ))),
        );
    }
    let mut controls = bar().justify_center();
    if v.workbench.busy {
        controls = controls.child(small(tr("正在处理文件…", "Working on files…"), t));
    } else {
        for (op, caption) in [
            ("files", tr("选择文件或 ZIP", "Choose files or ZIP")),
            ("folder", tr("打开文件夹", "Open folder")),
        ] {
            controls = controls.child(button(
                &format!("formats-{op}"),
                caption,
                op == "files",
                t,
                e.clone(),
                move |v, _| {
                    v.workbench.request("formats", op, Value::Null);
                },
            ));
        }
        if up.plan.is_some() {
            controls = controls.child(link(
                "formats-clear",
                tr("清除预览", "Clear preview"),
                false,
                t,
                e.clone(),
                |v, _| {
                    v.workbench.formats = State::default();
                    v.workbench.status.clear();
                },
            ));
        }
    }
    let compact = width < 610.;
    let hero_height = if up.plan.is_some() { 16. } else { 28. };
    let mut dropzone = panel(t)
        .py(hero_height)
        .items_center()
        .border_color(t.callout_border)
        .child(
            h_flex()
                .w(52.)
                .h(52.)
                .items_center()
                .justify_center()
                .rounded(16.)
                .bg(t.active_bg)
                .child(crate::icons::upload_tray(26., t.kit.accent)),
        );
    let headline = tr(
        "拖入目录，整理为可编辑的文档、表格与演示稿",
        "Drop a folder to create editable documents, sheets and presentations",
    );
    for line in
        crate::text_wrap::wrap_text_lines(headline, ((width - 52.) / 10.5).max(13.) as usize)
    {
        dropzone = dropzone.child(
            text(line)
                .size(if compact { 15. } else { 18. })
                .weight(650)
                .color(t.kit.text_primary),
        );
    }
    for line in crate::text_wrap::wrap_text_lines(
        tr(
            "先在本机预览。确认后才加入当前空间，隐藏目录不导入。",
            "Review locally before adding files. Hidden directories are excluded.",
        ),
        ((width - 50.) / 8.).max(12.) as usize,
    ) {
        dropzone = dropzone.child(text(line).size(13.).color(t.kit.text_secondary));
    }
    let mut supported = bar().justify_center();
    for (kind, caption) in [
        ("doc", "Markdown"),
        ("sheet", "CSV / TSV"),
        ("doc", "DOCX"),
        ("sheet", "XLSX"),
        ("slides", "PPTX"),
        ("base", "Bases"),
        ("board", "Canvas"),
        ("folder", "ZIP"),
    ] {
        supported = supported.child(
            h_flex()
                .items_center()
                .gap(5.)
                .px(6.)
                .py(4.)
                .child(crate::icons::file_kind(kind, 15.))
                .child(
                    text(caption)
                        .size(12.)
                        .weight(500)
                        .color(t.kit.text_secondary),
                ),
        );
    }
    root = root.child(
        dropzone
            .child(controls)
            .child(div().w_full().h(1.).bg(t.border_subtle))
            .child(supported),
    );
    if let Some(receipt) = formats::last_receipt(&v.snapshot) {
        if up.undo {
            root = root.child(
                panel(t)
                    .child(small(
                        tr(
                            "只撤销本次未更改的内容，保留后来修改或引用的项目。",
                            "Undo untouched items only. Later changes and linked items stay.",
                        ),
                        t,
                    ))
                    .child(
                        bar()
                            .child(button(
                                "formats-confirm-undo",
                                tr("确认撤销", "Confirm undo"),
                                true,
                                t,
                                e.clone(),
                                undo,
                            ))
                            .child(link(
                                "formats-cancel",
                                tr("取消", "Cancel"),
                                false,
                                t,
                                e.clone(),
                                |v, _| v.workbench.formats.undo = false,
                            )),
                    ),
            );
        } else {
            root = root.child(bar().child(link(
                "formats-undo",
                &format!(
                    "{} · {}",
                    tr("撤销上次导入", "Undo last import"),
                    receipt.count
                ),
                false,
                t,
                e.clone(),
                move |v, _| v.workbench.formats.undo = true,
            )));
        }
    }
    if let Some(plan) = &up.plan {
        root = root.child(preview::render(v, t, e, width, plan));
    }
    root
}

fn pages(v: &OpenLarkAppView, t: OpenLarkTheme, e: Entity<OpenLarkAppView>, len: usize) -> Div {
    let start = v.workbench.formats.offset;
    let mut pager = bar();
    if start >= PAGE {
        pager = pager.child(link(
            "formats-prev",
            label(v, "上一页", "Previous"),
            false,
            t,
            e.clone(),
            |v, _| v.workbench.formats.offset = v.workbench.formats.offset.saturating_sub(PAGE),
        ));
    }
    if len > PAGE {
        pager = pager.child(
            text(format!("{}–{} / {len}", start + 1, len.min(start + PAGE)))
                .size(12.)
                .color(t.kit.text_muted),
        );
    }
    if start + PAGE < len {
        pager = pager.child(link(
            "formats-next",
            label(v, "下一页", "Next"),
            false,
            t,
            e,
            |v, _| v.workbench.formats.offset += PAGE,
        ));
    }
    pager
}
const PAGE: usize = 12;
