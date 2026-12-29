//! Knowledge workspace rendered through Jian on the desktop and Web.
use super::controls;
use crate::{app_view::OpenLarkAppView, theme::OpenLarkTheme};
use jian_ui::prelude::*;
use openlark_core::knowledge::{
    bases,
    graph::Relation,
    links,
    properties::{self, FieldType},
    query::{self, Query, Saved},
    repair::{self, Plan, Rename},
    Hit, Index, Issue, Page,
};
use std::collections::BTreeSet;

mod board;
mod data;
mod editor;
mod library;
mod map;
mod network;
pub(crate) use editor::Inline;

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Section {
    #[default]
    Links,
    Graph,
    Repair,
    Properties,
    Views,
    Board,
}
#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Mode {
    #[default]
    Table,
    Cards,
    Kanban,
    Calendar,
}

#[derive(Default)]
pub struct State {
    active: Option<u64>,
    tab: Section,
    pane: Option<(u64, String)>,
    plan: Option<Plan>,
    undo: Option<Plan>,
    pending_ignore: Option<String>,
    folder: Option<Option<u64>>,
    field_kind: Option<FieldType>,
    field_confirm: bool,
    depth: bool,
    selection: Option<usize>,
    mode: Mode,
    base: Option<u64>,
    board: Option<u64>,
    dragged: Option<u64>,
    assigned: Option<u64>,
    offset: usize,
    show_documents: bool,
}

type View = OpenLarkAppView;
type Ctx<'a> = Context<'a, OpenLarkAppView>;
type Action = Entity<OpenLarkAppView>;
pub(super) struct Frame<'a> {
    v: &'a View,
    theme: OpenLarkTheme,
    e: Action,
    win: &'a Window,
    width: f32,
    index: Index<'a>,
    id: u64,
}
fn tr(v: &View, cn: &'static str, en: &'static str) -> &'static str {
    v.admin_extras.locale.text(cn, en)
}
fn status(v: &mut View, cn: &'static str, en: &'static str) {
    v.workbench.status = tr(v, cn, en).into()
}
fn short(s: &str, n: usize) -> String {
    let mut chars = s.chars();
    let mut res = chars
        .by_ref()
        .take(n)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>();
    if chars.next().is_some() {
        res.push('…')
    }
    res
}
fn row() -> Div {
    h_flex().w_full().flex_wrap().gap(7.).items_center()
}
fn column() -> Div {
    v_flex().w_full().min_w(0.).gap(10.)
}

impl Frame<'_> {
    fn state(&self) -> &State {
        &self.v.workbench.knowledge
    }
    fn l(&self, cn: &'static str, en: &'static str) -> &'static str {
        tr(self.v, cn, en)
    }
    fn value(&self, key: &str) -> &str {
        self.v.workbench.value(key)
    }
    fn button(
        &self,
        key: &str,
        label: &str,
        primary: bool,
        f: impl Fn(&mut View, &mut Ctx) + 'static,
    ) -> Div {
        controls::button(key, label, primary, self.theme, self.e.clone(), f)
    }
    fn link(
        &self,
        key: &str,
        label: &str,
        primary: bool,
        action: impl Fn(&mut View, &mut Ctx) + 'static,
    ) -> Div {
        controls::link(key, label, primary, self.theme, self.e.clone(), action)
    }
    fn input(&self, key: &str, label: &str) -> Div {
        controls::input(key, label, self.theme, self.e.clone(), self.win, self.v)
    }
    fn panel(&self) -> Div {
        column()
            .p(18.)
            .rounded(12.)
            .border_1()
            .border_color(self.theme.kit.border)
            .bg(self.theme.surface_card)
    }
    fn caption(&self, body: &str) -> Div {
        crate::text_wrap::wrapped_text(
            body,
            ((self.width - 50.) / 11.).max(18.) as usize,
            12.5,
            self.theme.kit.text_secondary,
            400,
        )
    }
    fn heading(&self, title: &str) -> Div {
        div().child(
            text(short(title, ((self.width - 50.) / 14.).max(10.) as usize))
                .size(15.)
                .weight(650)
                .color(self.theme.kit.text_primary),
        )
    }
    fn path(&self, id: u64) -> String {
        self.index
            .pages
            .get(&id)
            .map(|p| p.path.clone())
            .unwrap_or_else(|| "—".into())
    }
    fn open(&self, id: u64, line: usize, key: &str) -> Div {
        self.link(key, self.l("定位", "Open"), true, move |v, c| {
            jump(v, id, line, c)
        })
    }
    fn choose(&self, id: u64, key: &str) -> Div {
        let label = short(&self.path(id), if self.width < 450. { 13 } else { 26 });
        self.link(key, &label, id == self.id, move |v, c| select(v, id, c))
    }
    fn page(&self) -> &Page<'_> {
        &self.index.pages[&self.id]
    }
    fn pager(&self, len: usize, n: usize) -> Div {
        let i = self.state().offset;
        let mut line = row();
        if i > 0 {
            line = line.child(self.button("knowledge-previous", "←", false, move |v, _| {
                v.workbench.knowledge.offset = i.saturating_sub(n)
            }));
        }
        if len > n {
            line = line.child(self.caption(&format!(
                "{} – {} / {}",
                (i + 1).min(len),
                (i + n).min(len),
                len
            )))
        }
        if i + n < len {
            line = line.child(self.button("knowledge-next", "→", false, move |v, _| {
                v.workbench.knowledge.offset = i + n
            }));
        }
        line
    }
}

fn select(v: &mut View, id: u64, c: &mut Ctx) {
    let k = &mut v.workbench.knowledge;
    k.active = Some(id);
    k.plan = None;
    k.folder = None;
    k.offset = 0;
    k.selection = None;
    k.pane = None;
    k.show_documents = false;
    k.field_kind = None;
    k.field_confirm = false;
    for key in [
        "knowledge-title",
        "knowledge-anchor",
        "knowledge-replacement",
        "knowledge-prop-name",
        "knowledge-prop-value",
        "knowledge-lookup",
    ] {
        v.workbench.set(key, "");
    }
    v.go_project("knowledge", c);
}
fn jump(v: &mut View, id: u64, line: usize, c: &mut Ctx) {
    if !Index::new(&v.snapshot, v.active_workspace_id)
        .pages
        .contains_key(&id)
    {
        status(v, "来源不存在或无权访问", "Source unavailable");
        return;
    }
    v.close_project(c);
    v.visit_evidence(id, &format!("line:{line}"), c);
}
fn apply(v: &mut View, plan: Plan, c: &mut Ctx) {
    if plan.is_empty() {
        status(v, "没有需要提交的变更", "No changes to apply");
        return;
    }
    match plan.apply(&mut v.snapshot) {
        Ok(undo) => {
            v.workbench.knowledge.undo = Some(undo);
            v.workbench.knowledge.pending_ignore = None;
            v.workbench.knowledge.plan = None;
            status(
                v,
                "已更新，可撤销最近一次修改",
                "Updated. You can undo the last edit.",
            );
            v.project_changed(c)
        }
        Err(_) => status(
            v,
            "来源已变更，请再次预览",
            "Source changed. Preview again.",
        ),
    }
}
fn undo(v: &mut View, c: &mut Ctx) {
    if let Some(key) = v.workbench.knowledge.pending_ignore.take() {
        let space = v.active_workspace_id;
        let mut saved = Saved::read(&v.snapshot, space);
        saved.ignored.remove(&key);
        saved.save(&mut v.snapshot, space);
        status(v, "已取消忽略", "Mention restored");
        v.project_changed(c);
    } else if let Some(plan) = v.workbench.knowledge.undo.take() {
        match plan.apply(&mut v.snapshot) {
            Ok(_) => {
                status(v, "已撤销", "Undone");
                v.project_changed(c)
            }
            Err(_) => status(
                v,
                "文档已有新修改，已保留最新版本",
                "The document changed. Newer edits were preserved.",
            ),
        }
    }
}

pub fn render(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    width: f32,
    window: &Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let v = view;
    let index = Index::new(&v.snapshot, v.active_workspace_id);
    let state = &v.workbench.knowledge;
    let selected = state
        .active
        .filter(|id| index.pages.contains_key(id))
        .or_else(|| {
            index
                .pages
                .contains_key(&v.active_doc_id)
                .then_some(v.active_doc_id)
        })
        .or_else(|| {
            index
                .pages
                .values()
                .find(|p| p.meta.kind == "doc")
                .map(|p| p.meta.id)
        })
        .or_else(|| index.pages.keys().next().copied());
    let ui = Frame {
        v,
        theme,
        e: entity,
        win: window,
        width,
        index,
        id: selected.unwrap_or_default(),
    };
    let mut top = column().gap(15.);
    if selected.is_none() {
        return top.child(
            ui.panel()
                .child(ui.heading(ui.l("从笔记开始", "Start with a note")))
                .child(ui.caption(ui.l(
                    "打开笔记后，可用 [[ 建立双链，或把属性组织为表格。",
                    "Open notes to link them with [[ or browse their properties.",
                )))
                .child(ui.input("knowledge-new", ui.l("笔记标题", "Note title")))
                .child(ui.button(
                    "knowledge-add",
                    ui.l("新建笔记", "Create note"),
                    true,
                    |v, c| {
                        let title = v.workbench.value("knowledge-new").trim().to_owned();
                        if title.is_empty()
                            || title.starts_with('.')
                            || title.contains(['/', '\\', '[', ']', '#', '|'])
                        {
                            status(v, "请输入有效标题", "Enter a valid title");
                            return;
                        }
                        let id =
                            openlark_core::project::add_note(&mut v.snapshot, None, &title, "");
                        if let Some(meta) = v.snapshot.docs.iter_mut().find(|d| d.id == id) {
                            meta.workspace_id = v.active_workspace_id;
                        }
                        v.project_changed(c);
                        jump(v, id, 0, c);
                    },
                )),
        );
    }
    let id = ui.id;
    let mut line = row()
        .child(crate::icons::file_kind(&ui.page().meta.kind, 19.))
        .child(ui.button(
            "knowledge-documents",
            &short(
                &format!("{} ▾", ui.path(ui.id)),
                if width < 400. { 14 } else { 24 },
            ),
            false,
            |v, _| {
                let s = &mut v.workbench.knowledge;
                s.show_documents = !s.show_documents;
                s.offset = 0;
            },
        ))
        .child(ui.open(id, 0, "knowledge-open"));
    if state.undo.is_some() || state.pending_ignore.is_some() {
        line = line.child(ui.button("knowledge-undo", ui.l("撤销", "Undo"), false, undo));
    }
    top = top.child(line);
    if state.show_documents {
        let find = ui.value("knowledge-find").to_lowercase();
        let docs = ui
            .index
            .pages
            .values()
            .filter(|p| p.path.to_lowercase().contains(&find))
            .collect::<Vec<_>>();
        let mut list = row();
        for p in docs.iter().skip(state.offset).take(14) {
            list = list.child(ui.choose(p.meta.id, &format!("knowledge-select-{}", p.meta.id)))
        }
        return top
            .child(ui.input(
                "knowledge-find",
                ui.l("搜索目录与标题", "Find by folder or title"),
            ))
            .child(list)
            .child(ui.pager(docs.len(), 14));
    }
    let mut tabs = row().gap(if width < 500. { 4. } else { 15. });
    for (i, (tab, cn, en)) in [
        (Section::Links, "双链", "Links"),
        (Section::Graph, "图谱", "Graph"),
        (Section::Repair, "修复", "Repair"),
        (Section::Properties, "属性", "Properties"),
        (Section::Views, "视图", "Views"),
        (Section::Board, "画布", "Canvas"),
    ]
    .into_iter()
    .enumerate()
    {
        tabs = tabs.child(controls::tab(
            &format!("knowledge-tab-{i}"),
            ui.l(cn, en),
            state.tab == tab,
            theme,
            ui.e.clone(),
            move |v, c| {
                let s = &mut v.workbench.knowledge;
                s.tab = tab;
                s.offset = 0;
                s.dragged = None;
                v.go_project("knowledge", c);
            },
        ));
    }
    let body = match state.tab {
        Section::Links => library::render(&ui),
        Section::Graph => network::graph(&ui),
        Section::Repair => network::repair(&ui),
        Section::Properties => data::fields(&ui),
        Section::Views => data::views(&ui),
        Section::Board => board::render(&ui),
    };
    top.child(
        column()
            .gap(0.)
            .child(tabs)
            .child(div().h(1.).w_full().bg(theme.kit.border)),
    )
    .child(body)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
