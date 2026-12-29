//! Shared native + WebAssembly data references. This view works on the same
//! snapshot as each editor, so there is no background external data source.
use super::controls::{button, input, link, tab};
use crate::{app_view::OpenLarkAppView, i18n::Locale, theme::OpenLarkTheme};
use jian_ui::prelude::*;
use openlark_core::references::{
    self as refs, Binding, Change, Display, Error, Field, Impact, LinkRequest, Mode, Operation,
    Range, Reading, Source, Target,
};
use openlark_core::{project, BaseStatus, NavModule, WorkspaceSnapshot};
use std::collections::BTreeSet;
mod composer;
mod inspection;
mod review;
pub(crate) mod shortcuts;

type View = OpenLarkAppView;
type Handle = Entity<View>;
type Ctx<'a> = Context<'a, View>;

#[derive(Default, PartialEq, Eq, Copy, Clone)]
enum Panel {
    #[default]
    Create,
    Review,
    Library,
}

#[derive(Default)]
pub struct State {
    panel: Panel,
    source: Option<Source>,
    target: Option<Target>,
    mode: Mode,
    display: Display,
    dragging: Option<Source>,
    skipped: BTreeSet<u64>,
    history: Option<u64>,
    deletion: Option<Deletion>,
    next_poll: u64,
    page: usize,
    picker_page: usize,
    grid_page: usize,
    cell_col: usize,
    inserting: Option<(u64, u64, usize, u64)>,
    inspecting: bool,
    expanded: bool,
    active_text_doc: u64,
    active_text: std::collections::BTreeMap<String, u64>,
}

#[derive(Clone)]
struct Deletion {
    ids: Vec<u64>,
    record: Option<u64>,
    affected: Vec<Impact>,
}

fn message(v: &mut View, zh: &'static str, en: &'static str) {
    v.workbench.status = v.admin_extras.locale.text(zh, en).to_string();
}
fn failure(v: &mut View, err: Error) {
    let zh = match err {
        Error::Access => "仅可在有权限的同一工作区中引用",
        Error::Unavailable => "来源或目标已移除，请重新选择",
        Error::Missing => "找不到关联对象，请刷新",
        Error::Ambiguous => "文档中有重复引用段落，请使用不同的名称",
        Error::Edited => "目标块已被编辑或删除，未覆盖原文。可断开后重新绑定",
        Error::InvalidIndex => "引用索引无法读取，已停止操作",
        Error::Revoked => "来源访问已停用",
        Error::Chart => "图表需要 1 至 5 个非负整数。首列可作标签，末列须为数值",
        Error::SlideTable => "演示表格最多显示 4 行 × 4 列",
        Error::Limit => "引用数据过大，请缩小范围后重试",
        Error::Range => "请输入有效名称和范围（最多 512 个单元格）",
        Error::Stale => "数据已更新，请查看最新预览后重试",
        Error::Formula => "存在无法安全调整的公式，未插入行",
    };
    v.workbench.status = if matches!(v.admin_extras.locale, Locale::ZhCn | Locale::ZhTw) {
        zh.into()
    } else {
        err.to_string()
    };
}

fn panel(theme: OpenLarkTheme) -> Div {
    v_flex()
        .w_full()
        .gap(10.)
        .p(18.)
        .rounded(12.)
        .border_1()
        .border_color(theme.kit.border)
        .bg(theme.surface_card)
}
fn row() -> Div {
    h_flex().w_full().flex_wrap().gap(7.).items_center()
}
fn hint(s: &str, t: OpenLarkTheme, w: f32) -> Div {
    crate::text_wrap::wrapped_text(
        s,
        ((w - 42.) / if s.is_ascii() { 7.6 } else { 12.5 }).max(13.) as usize,
        12.5,
        t.kit.text_secondary,
        460,
    )
}
fn heading(s: &str, t: OpenLarkTheme) -> Div {
    div().child(
        text(s.to_owned())
            .size(15.)
            .weight(650)
            .color(t.kit.text_primary),
    )
}
fn step(t: OpenLarkTheme, n: &str, label: &str) -> Div {
    row()
        .gap(10.)
        .child(
            h_flex()
                .h(24.)
                .px(7.)
                .rounded(7.)
                .items_center()
                .bg(t.active_bg)
                .child(text(n.to_owned()).size(12.).weight(650).color(t.kit.accent)),
        )
        .child(heading(label, t))
}
fn empty(t: OpenLarkTheme, title: &str, desc: &str, w: f32, done: bool) -> Div {
    let (ink, bg) = if done {
        (t.status_done_fg, t.status_done_bg)
    } else {
        (t.kit.accent, t.active_bg)
    };
    let mut lines = v_flex().w_full().items_center().gap(3.);
    for sentence in desc.split_inclusive(['。', '.']) {
        let sentence = sentence.trim();
        if sentence.is_empty() {
            continue;
        }
        if super::controls::label_width(sentence, 12.5) <= w - 44. {
            lines = lines.child(super::controls::caption(
                sentence,
                12.5,
                450,
                t.kit.text_secondary,
            ));
        } else {
            lines = lines.child(hint(sentence, t, w));
        }
    }
    panel(t)
        .py(32.)
        .gap(12.)
        .items_center()
        .child(
            h_flex()
                .items_center()
                .justify_center()
                .w(44.)
                .h(44.)
                .rounded(13.)
                .bg(bg)
                .child(if done {
                    crate::icons::check(23., ink)
                } else {
                    crate::icons::link(22., ink)
                }),
        )
        .child(heading(title, t))
        .child(lines)
}
fn compact(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}…", s.chars().take(n).collect::<String>())
    } else {
        s.to_owned()
    }
}
fn mode_title(l: Locale, mode: Mode) -> &'static str {
    match mode {
        Mode::Frozen => l.text("固定版本", "Freeze"),
        Mode::Review => l.text("先审阅", "Review"),
        Mode::Follow => l.text("跟随来源", "Follow"),
    }
}
fn kind_title(l: Locale, k: Display) -> &'static str {
    match k {
        Display::Value => l.text("数值", "Value"),
        Display::Table => l.text("数据表", "Table"),
        Display::Chart => l.text("图表", "Chart"),
    }
}
fn field_title(l: Locale, f: Field) -> &'static str {
    match f {
        Field::Title => l.text("标题", "Title"),
        Field::Owner => l.text("负责人", "Owner"),
        Field::Status => l.text("状态", "Status"),
        Field::Priority => l.text("优先级", "Priority"),
        Field::Estimate => l.text("工期", "Days"),
        Field::Progress => l.text("进度", "Progress"),
        Field::Due => l.text("截止日", "Due"),
        Field::Module => l.text("模块", "Module"),
    }
}

fn source_name(ws: &WorkspaceSnapshot, l: Locale, source: &Source) -> String {
    if !refs::can_link(ws, source.id()) {
        return l.text("来源不可用", "Unavailable").into();
    }
    let name = project::path(ws, source.id());
    let selector = match source {
        Source::Cells { doc, tab, range } => {
            let title = ws
                .sheets
                .iter()
                .find(|s| s.doc_id == *doc)
                .and_then(|s| s.sheets.iter().find(|s| s.id == *tab))
                .map(|s| s.title.as_str())
                .unwrap_or("—");
            format!("{title} · {}", range.a1())
        }
        Source::Record { record, field, .. } => format!("#{record} · {}", field_title(l, *field)),
        Source::Filter { status, field, .. } => format!(
            "{} · {}",
            status
                .map(|s| s.label())
                .unwrap_or(l.text("全部记录", "All rows")),
            field_title(l, *field)
        ),
    };
    format!("{name} / {selector}")
}
fn target_name(ws: &WorkspaceSnapshot, l: Locale, b: &Binding) -> String {
    let name = project::path(ws, b.target.id());
    let place = match b.target {
        Target::Doc { .. } => l.text("段落", "Paragraph"),
        Target::Slide { .. } => l.text("幻灯片", "Slide"),
        Target::Board { .. } => l.text("白板", "Board"),
    };
    let pos = b
        .locator(ws)
        .ok()
        .and_then(|x| x.split_once(':')?.1.parse::<usize>().ok())
        .map(|n| format!(" {}", n + 1))
        .unwrap_or_default();
    format!("{name} · {place}{pos} · {}", b.caption)
}

impl OpenLarkAppView {
    /// A short poll also sees source edits made by collaborators or AI.
    /// Don't steal focus or touch a document while its text is being edited.
    pub fn reference_tick(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.snapshot.projects.contains_key("references") {
            if !self.workbench.references.active_text.is_empty() {
                self.workbench.references.active_text.clear();
                cx.notify();
                return true;
            }
            return false;
        }
        let now = crate::evidence::timestamp();
        let state = &mut self.workbench.references;
        if state.next_poll > now && state.next_poll - now < 2500 {
            return false;
        }
        state.next_poll = now.saturating_add(1600);
        let changed = shortcuts::update_badges(self, cx);
        if !self.workbench.open
            && (self.presenter_mode
                || (self.active_module == NavModule::Doc && self.active_block_id.is_some())
                || (self.active_module == NavModule::Slides && self.slide_edit_target.is_some())
                || (self.active_module == NavModule::Whiteboard
                    && self.selected_board_node_id.is_some()))
        {
            return changed;
        }
        if self.sheet_editing_cell.is_some() || self.base_edit_cell.is_some() {
            return changed;
        }
        match refs::follow(&mut self.snapshot, now) {
            Ok(0) => {}
            Ok(_) => {
                self.project_changed(cx);
                shortcuts::update_badges(self, cx);
                return true;
            }
            Err(err) if self.workbench.open && self.workbench.section == "references" => {
                let prev = self.workbench.status.clone();
                failure(self, err);
                if prev != self.workbench.status {
                    cx.notify();
                    return true;
                }
            }
            _ => {}
        }
        changed
    }
    pub(crate) fn reference_delete_guard(
        &mut self,
        ids: &[u64],
        record: Option<u64>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.snapshot.projects.contains_key("references") {
            return false;
        }
        match refs::impacts(&self.snapshot, ids, record) {
            Ok(affected) if affected.is_empty() => return false,
            Ok(affected) => {
                self.workbench.references.deletion = Some(Deletion {
                    ids: ids.to_vec(),
                    record,
                    affected,
                });
                self.go_project("references", cx)
            }
            Err(e) => {
                self.go_project("references", cx);
                failure(self, e)
            }
        }
        true
    }
}

fn deletion(v: &View, t: OpenLarkTheme, e: Handle, w: f32, p: &Deletion) -> Div {
    let l = v.admin_extras.locale;
    let mut body=panel(t).child(heading(l.text("移除前检查引用","Review before deleting"),t))
        .child(hint(l.text("移除后这些位置将保留已采纳的内容，无法再读取原记录。筛选结果将随来源变化。","These places keep accepted values but lose direct access to the removed record. Live filters will reflect deletions."),t,w));
    for a in &p.affected {
        body = body.child(hint(
            &format!(
                "{} · {} · {} · {}",
                a.title,
                kind_title(l, a.display),
                a.location,
                a.owner
            ),
            t,
            w,
        ))
    }
    body.child(
        row()
            .child(button(
                "ref-cancel-delete",
                l.text("取消并返回", "Cancel"),
                true,
                t,
                e.clone(),
                |v, c| {
                    v.workbench.references.deletion = None;
                    v.close_project(c)
                },
            ))
            .child(button(
                "ref-confirm-delete",
                l.text("确认移除", "Remove anyway"),
                false,
                t,
                e,
                |v, c| {
                    let Some(p) = v.workbench.references.deletion.take() else {
                        return;
                    };
                    if refs::impacts(&v.snapshot, &p.ids, p.record).ok().as_ref()
                        != Some(&p.affected)
                    {
                        failure(v, Error::Stale);
                        return;
                    }
                    if let Some(r) = p.record {
                        if p.ids.first() != Some(&v.active_base_doc_id) {
                            failure(v, Error::Stale);
                            return;
                        }
                        v.delete_record_after_review(r);
                    } else {
                        for id in p.ids {
                            v.trash_after_review(id, c);
                        }
                        v.selected_doc_ids.clear();
                    }
                    v.close_project(c);
                },
            )),
    )
}

pub fn render(v: &View, t: OpenLarkTheme, e: Handle, w: f32, win: &Window, _cx: &mut Ctx) -> Div {
    let state = &v.workbench.references;
    let l = v.admin_extras.locale;
    if let Some(p) = &state.deletion {
        return deletion(v, t, e, w, p);
    }
    let mut nav = row().gap(if w < 450. { 3. } else { 16. });
    let changes = refs::preview(&v.snapshot);
    let count = changes.as_ref().map(Vec::len).unwrap_or(0);
    for (id, name, kind) in [
        (
            "ref-compose",
            l.text("插入引用", "New link").to_owned(),
            Panel::Create,
        ),
        (
            "ref-review",
            format!("{} · {count}", l.text("更新审阅", "Review")),
            Panel::Review,
        ),
        (
            "ref-linked",
            l.text("引用与历史", "Links & history").to_owned(),
            Panel::Library,
        ),
    ] {
        nav = nav.child(tab(
            id,
            &name,
            kind == state.panel,
            t,
            e.clone(),
            move |v, _| {
                let st = &mut v.workbench.references;
                st.panel = kind;
                st.page = 0;
                st.dragging = None;
                st.inserting = None;
                v.workbench.scroll = 0.;
                v.workbench.status.clear();
            },
        ));
    }
    let body = match state.panel {
        Panel::Create => composer::compose(v, t, e, w, win),
        Panel::Review => review::review(v, t, e, w, changes),
        Panel::Library => review::library(v, t, e, w, win),
    };
    v_flex()
        .w_full()
        .gap(17.)
        .child(
            v_flex()
                .w_full()
                .gap(0.)
                .child(nav)
                .child(div().h(1.).w_full().bg(t.kit.border)),
        )
        .child(body)
}
