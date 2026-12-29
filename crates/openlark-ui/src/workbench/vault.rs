use super::{controls::*, *};
use crate::text_wrap::wrapped_text;
use openlark_core::{
    project,
    vault::{self, Library},
};
use serde_json::json;
use std::collections::BTreeSet;
mod folder;
type View = OpenLarkAppView;
type Cx<'a> = Context<'a, View>;

#[derive(Default)]
pub struct State {
    local: Library,
    fragments: BTreeMap<u64, String>,
    selected: BTreeSet<String>,
    focused: String,
    scan: Option<Library>,
    stage: Option<Review>,
    destination: Option<(u64, u64, String)>,
    tab: u8,
    page: usize,
    line_page: usize,
    anchor: Option<usize>,
    watch: u64,
}
enum Review {
    Batch(Vec<String>),
    Fragment(String, String),
    Replace(String, u64, u64, String),
}
fn status(v: &mut View, zh: &'static str, en: &'static str) {
    v.workbench.status = v.admin_extras.locale.text(zh, en).into()
}

pub fn capture(v: &mut View, cx: &mut Cx) {
    v.go_project("vault", cx);
    v.workbench.vault.tab = 0;
    let date = project::today();
    if v.workbench.value("journal-date").is_empty() {
        v.workbench.set("journal-date", date);
    }
    if let Some(d) = v
        .active_doc_meta()
        .filter(|_| v.workbench.value("journal-source").is_empty())
    {
        let title = d.title.clone();
        v.workbench.set("journal-source", title);
    }
    v.workbench.request("vault", "clipboard", Value::Null);
}
pub fn watch(v: &mut View) {
    let state = &v.workbench;
    if cfg!(target_arch = "wasm32")
        || !state.open
        || state.section != "vault"
        || state.vault.tab != 1
        || state.vault.local.files.is_empty()
        || state.busy
        || state.vault.scan.is_some()
        || state.vault.stage.is_some()
    {
        return;
    }
    let now = crate::evidence::timestamp();
    if now.saturating_sub(state.vault.watch) > 30_000 {
        v.workbench.vault.watch = now;
        v.workbench.request("vault", "watch", Value::Null);
    }
}

pub fn finish(v: &mut View, op: &str, result: Result<Value, String>, cx: &mut Cx) {
    let data = match result {
        Ok(x) if x.is_null() => return,
        Ok(x) => x,
        Err(e) => {
            v.workbench.status = e;
            return;
        }
    };
    if op == "clipboard" {
        if let Some(clip) = data.as_str() {
            let existing = v.workbench.value("journal-body");
            let combined = if existing.is_empty() {
                clip.to_owned()
            } else {
                format!("{existing}\n\n{clip}")
            };
            v.workbench.set("journal-body", combined);
            status(
                v,
                "剪贴板内容仅预览，确认追加后才会同步",
                "Preview only. Append to sync this clip.",
            );
        }
    } else if op == "write" {
        if let (Some(name), Some(body)) = (data["path"].as_str(), data["body"].as_str()) {
            let state = &mut v.workbench.vault;
            if let Some(f) = state.local.files.get_mut(name) {
                *f = body.to_string();
                if let Some(b) = state.local.links.get_mut(name) {
                    b.base = body.to_string();
                    if let Some(c) = v
                        .snapshot
                        .doc_contents
                        .iter()
                        .find(|d| d.doc_id == b.id && d.markdown == body)
                    {
                        b.revision = c.revision
                    }
                }
            }
            status(v, "已写回所选文件", "Saved only the selected file");
        }
    } else {
        let files = serde_json::from_value(data)
            .map_err(|_| "无法解析文件列表")
            .and_then(Library::read);
        match files {
            Err(err) => v.workbench.status = err.into(),
            Ok(next) if op == "open" => {
                v.workbench.vault = State {
                    local: next,
                    tab: 1,
                    watch: crate::evidence::timestamp(),
                    ..Default::default()
                };
                v.workbench.set("note-filter", "");
                v.workbench.set("note-selection", "");
                status(
                    v,
                    "只读预览。还没有上传任何文件。",
                    "Read only. No files have been uploaded.",
                );
            }
            Ok(next) => {
                let state = &mut v.workbench.vault;
                if !state.local.diff(&next).empty() {
                    state.scan = Some(next);
                    status(
                        v,
                        "发现外部修改，请先对比",
                        "External changes detected. Compare before continuing.",
                    );
                } else if op != "watch" {
                    status(v, "本地文件未改变", "Local files are unchanged");
                }
            }
        }
    }
    cx.notify();
}

pub(super) fn journal(v: &mut View, cx: &mut Cx, open: bool) {
    let date = v.workbench.value("journal-date").trim();
    let day = if date.is_empty() {
        project::today()
    } else {
        date.to_owned()
    };
    let template = v.workbench.value("journal-template").to_owned();
    let body = v.workbench.value("journal-body");
    let source = v.workbench.value("journal-source");
    if !open && body.trim().is_empty() {
        status(v, "请先输入内容", "Enter some text first");
        return;
    }
    match vault::journal(
        &mut v.snapshot,
        v.active_workspace_id,
        &day,
        &template,
        if open { "" } else { body },
        if open { "" } else { source },
    ) {
        Ok(id) => {
            if !open {
                v.workbench.set("journal-body", "");
                v.workbench.set("journal-source", "");
            }
            v.project_changed(cx);
            if open {
                v.close_project(cx);
                v.open_doc(id, cx)
            } else {
                status(v, "已追加到置顶日记", "Added to the pinned journal")
            }
        }
        Err(e) => v.workbench.status = e.to_string(),
    }
}
fn destination(v: &View) -> Option<(u64, u64, String)> {
    v.snapshot
        .workspaces
        .iter()
        .find(|w| w.id == v.active_workspace_id)
        .map(|w| (w.id, w.owner_id, w.name.clone()))
}
fn apply(v: &mut View, cx: &mut Cx) {
    let state = &mut v.workbench.vault;
    let space = v.active_workspace_id;
    if state.destination.take().is_none_or(|(id, owner, name)| {
        id != space
            || !v
                .snapshot
                .workspaces
                .iter()
                .any(|w| w.id == id && w.name == name && w.owner_id == owner)
    }) {
        state.stage = None;
        status(
            v,
            "目标空间已经变更，请重新预览",
            "Destination changed. Review again.",
        );
        return;
    }
    match state.stage.take() {
        Some(Review::Batch(names)) => {
            if let Err(e) = state.local.promote(&mut v.snapshot, &names, space) {
                v.workbench.status = e.into();
                return;
            }
            state.selected.clear();
        }
        Some(Review::Fragment(name, body)) => {
            let id = project::add_note(&mut v.snapshot, None, &name, &body);
            if let Some(d) = v.snapshot.docs.iter_mut().find(|d| d.id == id) {
                d.workspace_id = space;
            }
            state.fragments.insert(id, state.focused.clone());
            v.workbench.set("note-selection", "");
        }
        Some(Review::Replace(name, id, version, before)) => {
            if !v
                .snapshot
                .docs
                .iter()
                .any(|d| d.id == id && d.workspace_id == space && !d.trashed)
            {
                status(v, "源文档已不可用", "Source no longer available");
                return;
            }
            let Some(doc) = v
                .snapshot
                .doc_contents
                .iter_mut()
                .find(|d| d.doc_id == id && d.revision == version && d.markdown == before)
            else {
                status(
                    v,
                    "云端已更新，请重新比较",
                    "Cloud content changed. Review again.",
                );
                return;
            };
            let Some(value) = state.local.files.get(&name) else {
                return;
            };
            doc.markdown.clone_from(value);
            doc.revision = doc.revision.saturating_add(1);
            if let Some(b) = state.local.links.get_mut(&name) {
                b.revision = doc.revision;
                b.base.clone_from(value);
            }
        }
        None => return,
    }
    v.project_changed(cx);
    status(
        v,
        "已复制到当前工作区，原文件保持不变",
        "Copied to this workspace. Local files unchanged.",
    );
}

fn short(s: &str, n: usize) -> String {
    let mut result = s.chars().take(n).collect::<String>();
    if result.len() != s.len() {
        result.push('…')
    }
    result
}
fn sheet(t: OpenLarkTheme) -> Div {
    v_flex()
        .w_full()
        .min_w(0.)
        .gap(12.)
        .p(16.)
        .rounded(12.)
        .border_1()
        .border_color(t.kit.border)
        .bg(t.surface_card)
}
fn heading(label: &str, icon: crate::icons::SvgIcon, t: OpenLarkTheme) -> Div {
    h_flex().w_full().items_center().gap(9.).child(icon).child(
        text(label.to_owned())
            .size(16.)
            .weight(650)
            .color(t.kit.text_primary),
    )
}
fn preview(value: &str, w: f32, t: OpenLarkTheme) -> Div {
    div()
        .w_full()
        .p(10.)
        .rounded(8.)
        .bg(t.surface_subtle)
        .child(wrapped_text(
            &short(value, 1100),
            ((w - 32.) / 8.).max(12.) as usize,
            13.,
            t.kit.text_primary,
            400,
        ))
}

pub fn render(
    v: &View,
    t: OpenLarkTheme,
    e: Entity<View>,
    w: f32,
    win: &Window,
    _cx: &mut Cx,
) -> Div {
    let l = v.admin_extras.locale;
    let tr = |a: &'static str, b: &'static str| l.text(a, b);
    let state = &v.workbench.vault;
    let tabs = h_flex()
        .w_full()
        .gap(12.)
        .flex_wrap()
        .child(tab(
            "daily-tab",
            tr("每日笔记", "Daily note"),
            state.tab == 0,
            t,
            e.clone(),
            |v, _| {
                v.workbench.vault.tab = 0;
                v.workbench.scroll = 0.
            },
        ))
        .child(tab(
            "vault-tab",
            tr("私人文件夹", "Private folder"),
            state.tab == 1,
            t,
            e.clone(),
            |v, _| {
                v.workbench.vault.tab = 1;
                v.workbench.scroll = 0.
            },
        ));
    let col = v_flex().w_full().min_w(0.).gap(16.).child(
        v_flex()
            .w_full()
            .child(tabs)
            .child(div().w_full().h(1.).bg(t.kit.border)),
    );
    if state.tab == 0 {
        let day = project::today();
        let mut r = h_flex()
            .w_full()
            .gap(8.)
            .child(crate::icons::clock(18., t.kit.accent))
            .flex_wrap()
            .items_center()
            .child(link("daily-today", &day, false, t, e.clone(), |v, _| {
                v.workbench.set("journal-date", project::today())
            }))
            .child(button(
                "daily-open",
                tr("打开或新建日记", "Open or create journal"),
                false,
                t,
                e.clone(),
                |v, c| journal(v, c, true),
            ));
        r = r.child(
            text(tr(
                "默认今天，可补写其他日期",
                "Today by default. Backdating supported.",
            ))
            .size(12.)
            .color(t.kit.text_muted),
        );
        let saved = v
            .snapshot
            .projects
            .get("journalTemplate")
            .and_then(Value::as_str)
            .unwrap_or("");
        let settings = sheet(t)
            .child(r)
            .child(input(
                "journal-date",
                tr("日期 YYYY-MM-DD", "Date YYYY-MM-DD"),
                t,
                e.clone(),
                win,
                v,
            ))
            .child(input(
                "journal-template",
                tr(
                    "模板 · 用 {{date}} 插入日期",
                    "Template · use {{date}} for date",
                ),
                t,
                e.clone(),
                win,
                v,
            ))
            .child(
                h_flex()
                    .gap(6.)
                    .flex_wrap()
                    .child(link(
                        "template-save",
                        tr("保存模板", "Save template"),
                        false,
                        t,
                        e.clone(),
                        |v, c| {
                            let template = v.workbench.value("journal-template").to_string();
                            v.snapshot
                                .projects
                                .insert("journalTemplate".into(), template.into());
                            v.project_changed(c)
                        },
                    ))
                    .when(!saved.is_empty(), |row| {
                        row.child(link(
                            "template-apply",
                            tr("使用已存模板", "Load template"),
                            false,
                            t,
                            e.clone(),
                            |v, _| {
                                if let Some(template) = v
                                    .snapshot
                                    .projects
                                    .get("journalTemplate")
                                    .and_then(Value::as_str)
                                {
                                    v.workbench.set("journal-template", template);
                                }
                            },
                        ))
                    }),
            );
        let editor = sheet(t)
            .border_color(t.callout_border)
            .child(heading(
                tr("快速收集", "Quick capture"),
                crate::icons::edit(18., t.kit.accent),
                t,
            ))
            .child(field(
                "journal-body",
                tr(
                    "输入或粘贴选区，预览后再追加",
                    "Type or paste a selection before appending",
                ),
                t,
                e.clone(),
                win,
                v,
                Some(((w - 34.).max(120.), 7)),
            ))
            .child(input(
                "journal-source",
                tr(
                    "出处（可选，将与内容一起保存）",
                    "Source (optional, included in note)",
                ),
                t,
                e.clone(),
                win,
                v,
            ))
            .child(
                h_flex()
                    .gap(6.)
                    .flex_wrap()
                    .child(link(
                        "journal-paste",
                        tr("预览剪贴板", "Preview clipboard"),
                        false,
                        t,
                        e.clone(),
                        capture,
                    ))
                    .child(button(
                        "journal-add",
                        tr("追加到工作区日记", "Append to workspace journal"),
                        true,
                        t,
                        e,
                        |v, c| journal(v, c, false),
                    )),
            );
        return col.child(editor).child(settings);
    }
    col.child(folder::render(
        v,
        t,
        e,
        (w - 34.).max(120.),
        win,
        sheet(t).child(heading(
            tr("私人文件夹", "Private folder"),
            crate::icons::lock(true, 18., t.kit.accent),
            t,
        )),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jian_ui::WgpuWindowHost;

    #[test]
    fn workspace_switch_discards_review_and_late_clipboard_responses() {
        let mut host = WgpuWindowHost::new_scene_only(1100, 800, 1.);
        let mut s = openlark_core::hosted::workspace(None, "Tester".into(), "2027-01-01".into());
        s.workspaces.push(openlark_core::Workspace {
            id: 2,
            name: "Other".into(),
            owner_id: 1,
        });
        let view = View::spawn_initial(host.app_mut(), None, Some(s));
        host.update_entity(&view, |v, c| {
            v.go_project("vault", c);
            v.workbench.vault.destination = destination(v);
            v.workbench.vault.stage =
                Some(Review::Fragment("Personal".into(), "not shared".into()));
            v.snapshot.workspaces[0].name = "Renamed".into();
            apply(v, c);
            assert!(v.snapshot.docs.is_empty());
            capture(v, c);
            let id = v.workbench.take().unwrap().id;
            v.workbench.set("journal-body", "before");
            v.finish_project(id, Ok(json!("incoming")), c);
            assert_eq!(v.workbench.value("journal-body"), "before\n\nincoming");
            capture(v, c);
            let old = v.workbench.take().unwrap().id;
            v.close_project(c);
            v.switch_workspace(2, c);
            assert!(v.workbench.value("journal-body").is_empty());
            capture(v, c);
            let next = v.workbench.take().unwrap().id;
            assert_ne!(old, next);
            v.finish_project(old, Ok(json!("unrelated private data")), c);
            assert!(v.workbench.value("journal-body").is_empty());
            assert!(v.workbench.busy);
            v.finish_project(next, Ok(json!("selected")), c);
            assert_eq!(v.workbench.value("journal-body"), "selected");
        });
    }
}
