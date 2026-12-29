//! One project workbench for both the native and web hosts.
use crate::app_view::OpenLarkAppView as View;
use crate::i18n::Locale;
use crate::theme::OpenLarkTheme;
use crate::workbench::controls;
use jian_ui::prelude::*;
use openlark_core::{automation as a, project};
use std::collections::{BTreeMap, BTreeSet};
mod compose;
mod report;
mod routing;
mod workflow;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Page {
    #[default]
    Sources,
    Draft,
    Model,
    Tasks,
    Timeline,
    Reports,
    Inbox,
}

#[derive(Default)]
pub struct State {
    page: Page,
    scope: Option<a::Scope>,
    show_projects: bool,
    doc: Option<u64>,
    offset: usize,
    picked: Vec<a::Source>,
    templates: BTreeSet<u64>,
    proposal: Option<a::Proposal>,
    receipt: Option<a::Receipt>,
    route: BTreeMap<a::Scope, routing::Route>,
    sending: Option<routing::Pending>,
    consent: Option<routing::Approval>,
    board: Option<u64>,
    milestone: Option<String>,
    drag: Option<(f32, String)>,
    schedule: Option<a::Schedule>,
    report: Option<(String, String)>,
    selected: BTreeSet<String>,
    show_all: bool,
    show_snoozed: bool,
    sync_check: u64,
    reports_checked: String,
}

fn scope(v: &View) -> a::Scope {
    v.workbench
        .automation
        .scope
        .filter(|s| s.valid(&v.snapshot))
        .unwrap_or_else(|| a::Scope::root(v.active_workspace_id))
}

fn page(v: &mut View, page: Page) {
    v.workbench.automation.page = page;
    v.workbench.scroll = 0.;
    v.workbench.status.clear();
}

fn switch(v: &mut View, scope: a::Scope) {
    let previous = std::mem::take(&mut v.workbench.automation);
    v.workbench.automation = State {
        scope: Some(scope),
        route: previous.route,
        ..Default::default()
    };
    v.workbench
        .fields
        .retain(|k, _| !k.starts_with("automation-"));
    page(v, Page::Sources);
}

fn clear_preview(v: &mut View) {
    let a = &mut v.workbench.automation;
    a.proposal = None;
    a.consent = None;
    a.sending = None;
    v.workbench
        .fields
        .retain(|k, _| !k.starts_with("automation-redact-"));
}

fn run(v: &mut View, cx: &mut Context<View>, result: a::Result<String>) {
    match result {
        Ok(status) => {
            v.workbench.status = status;
            v.project_changed(cx);
        }
        Err(msg) => {
            v.workbench.status = msg;
            cx.notify();
        }
    }
}

fn visit(v: &mut View, cx: &mut Context<View>, anchor: &a::Anchor) {
    let s = &v.snapshot;
    let id = anchor.doc;
    if !scope(v).contains(s, id) {
        return;
    }
    let locator = match &anchor.location {
        a::Location::Line(i) => format!("line:{i}"),
        a::Location::Cell { sheet, a1 } => {
            let tab = s
                .sheets
                .iter()
                .find(|w| w.doc_id == id)
                .and_then(|w| w.sheets.iter().position(|t| t.id == *sheet))
                .unwrap_or_default();
            let (r, c) = openlark_core::parse_a1(a1).unwrap_or_default();
            format!("cell:{tab}:{r}:{c}")
        }
        a::Location::Slide(page) => {
            let i = s
                .slides
                .iter()
                .find(|w| w.doc_id == id)
                .and_then(|w| w.pages.iter().position(|p| p.id == *page))
                .unwrap_or_default();
            format!("slide:{i}")
        }
        a::Location::Task(row) => {
            let i = s
                .bases
                .iter()
                .find(|w| w.doc_id == id)
                .and_then(|w| w.records.iter().position(|r| r.id == *row))
                .unwrap_or_default();
            format!("record:{i}")
        }
    };
    v.close_project(cx);
    v.visit_evidence(id, &locator, cx);
    if let Some(index) = locator
        .strip_prefix("record:")
        .and_then(|i| i.parse::<usize>().ok())
    {
        v.selected_base_row = index;
        cx.notify();
    }
}

pub fn poll(v: &mut View, cx: &mut Context<View>) -> bool {
    let changed = routing::poll(v, cx);
    let now = crate::evidence::timestamp();
    if now.saturating_sub(v.workbench.automation.sync_check) < 1000
        || !v.snapshot.projects.contains_key("automation")
    {
        return changed;
    }
    v.workbench.automation.sync_check = now;
    let today = project::today();
    let mut modified = a::sync_checks(&mut v.snapshot, &today).unwrap_or_default() > 0;
    if today != v.workbench.automation.reports_checked {
        v.workbench.automation.reports_checked = today.clone();
        modified |= a::archive_due(&mut v.snapshot, &today).unwrap_or_default() > 0;
    }
    if modified {
        v.project_changed(cx);
        return true;
    }
    changed
}

struct Ui<'a> {
    v: &'a View,
    t: OpenLarkTheme,
    e: Entity<View>,
    window: &'a Window,
    width: f32,
    scope: a::Scope,
    locale: Locale,
    state: &'a State,
}

fn trim(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out = s.chars().take(n.saturating_sub(1)).collect::<String>();
    out.push('…');
    out
}

impl Ui<'_> {
    fn tr(&self, zh: &'static str, en: &'static str) -> &'static str {
        self.locale.text(zh, en)
    }
    fn button(
        &self,
        id: &str,
        label: &str,
        on: bool,
        handler: impl Fn(&mut View, &mut Context<View>) + 'static,
    ) -> Div {
        let key = format!("automation-{id}");
        if id.starts_with("tab-") {
            return controls::tab(&key, label, on, self.t, self.e.clone(), handler);
        }
        if matches!(
            id,
            "import"
                | "settings"
                | "current"
                | "first"
                | "previous"
                | "next"
                | "model"
                | "refresh"
                | "task-turn"
                | "to-sources"
                | "to-notes"
                | "undo"
                | "tasks"
                | "none"
                | "all"
                | "snoozed"
                | "pending"
        ) || [
            "goto-",
            "remove-",
            "open-",
            "origin-",
            "inbox-open-",
            "doc-",
            "project-",
        ]
        .iter()
        .any(|prefix| id.starts_with(prefix))
        {
            return controls::link(&key, label, on, self.t, self.e.clone(), handler);
        }
        controls::button(&key, label, on, self.t, self.e.clone(), handler)
    }
    fn input(&self, id: &str, label: &str) -> Div {
        controls::input(
            &format!("automation-{id}"),
            label,
            self.t,
            self.e.clone(),
            self.window,
            self.v,
        )
    }
    fn column(&self) -> Div {
        v_flex().w_full().min_w(0.).gap(12.).flex_shrink_0()
    }
    fn card(&self) -> Div {
        self.column()
            .rounded(12.)
            .border_1()
            .border_color(self.t.kit.border)
            .p(if self.width < 460. { 12. } else { 16. })
            .bg(self.t.surface_card)
    }
    fn row(&self) -> Div {
        h_flex()
            .w_full()
            .min_w(0.)
            .gap(8.)
            .flex_wrap()
            .items_center()
            .flex_shrink_0()
    }
    fn caption(&self, label: &str) -> Div {
        self.lines(label, 12.5, self.t.kit.text_secondary)
    }
    fn title(&self, label: &str) -> Div {
        crate::text_wrap::wrapped_text(
            label,
            ((self.width - 64.) / 9.7).max(12.) as usize,
            15.,
            self.t.kit.text_primary,
            650,
        )
    }
    fn lines(&self, label: &str, size: f32, color: Color) -> Div {
        let width = (self.width - 52.).max(120.);
        let mut block = v_flex().w_full().gap(2.).flex_shrink_0();
        for line in label.lines() {
            let mut s = String::new();
            let mut length = 0.;
            for c in line.chars() {
                let step = if c.is_ascii() {
                    size * 0.65
                } else {
                    size * 1.1
                };
                if length + step >= width && !s.is_empty() {
                    block = block.child(text(std::mem::take(&mut s)).size(size).color(color));
                    length = 0.;
                }
                length += step;
                s.push(c);
            }
            if !s.is_empty() {
                block = block.child(text(s).size(size).color(color))
            }
        }
        block
    }

    fn projects(&self) -> Div {
        let scope = self.scope;
        let mut body = self.column().child(
            self.row()
                .child(crate::icons::folder_color(19.))
                .child(self.button(
                    "project",
                    &format!("{}  ▾", trim(&scope.label(&self.v.snapshot), 22)),
                    false,
                    |v, _| {
                        let a = &mut v.workbench.automation;
                        a.show_projects = !a.show_projects;
                    },
                ))
                .child(
                    text(self.tr("按工作区或项目文件夹筛选", "Workspace or project folder"))
                        .size(12.)
                        .color(self.t.kit.text_muted),
                ),
        );
        if self.state.show_projects {
            let mut choices = self.row();
            for (i, project) in a::scopes(&self.v.snapshot).into_iter().enumerate() {
                let label = trim(&project.label(&self.v.snapshot), 22);
                choices = choices.child(self.button(
                    &format!("project-{i}"),
                    &label,
                    scope == project,
                    move |v, _| switch(v, project),
                ));
            }
            body = body.child(choices);
        }
        body
    }
}

pub fn render(
    view: &View,
    theme: OpenLarkTheme,
    entity: Entity<View>,
    width: f32,
    window: &Window,
    _cx: &mut Context<View>,
) -> Div {
    let ui = Ui {
        v: view,
        t: theme,
        e: entity,
        width,
        window,
        scope: scope(view),
        locale: view.admin_extras.locale,
        state: &view.workbench.automation,
    };
    let mut tabs = ui.row().gap(if width < 800. { 4. } else { 12. });
    for (i, (target, title)) in [
        (Page::Sources, ui.tr("选取材料", "Sources")),
        (Page::Draft, ui.tr("审阅提案", "Review")),
        (Page::Model, ui.tr("模型与范围", "Model access")),
        (Page::Tasks, ui.tr("任务", "Tasks")),
        (Page::Timeline, ui.tr("排期", "Schedule")),
        (Page::Reports, ui.tr("周报与模板", "Reports")),
        (Page::Inbox, ui.tr("行动收件箱", "Inbox")),
    ]
    .into_iter()
    .enumerate()
    {
        tabs = tabs.child(ui.button(
            &format!("tab-{i}"),
            title,
            target == ui.state.page,
            move |v, _| page(v, target),
        ));
    }
    let pane = match ui.state.page {
        Page::Sources => ui.sources(),
        Page::Draft => ui.draft(),
        Page::Model => ui.model(),
        Page::Tasks => ui.tasks(),
        Page::Timeline => ui.timeline(),
        Page::Reports => ui.reports(),
        Page::Inbox => ui.inbox(),
    };
    ui.column()
        .gap(16.)
        .child(
            v_flex()
                .w_full()
                .child(tabs)
                .child(div().w_full().h(1.).bg(theme.kit.border)),
        )
        .child(ui.projects())
        .child(pane)
}

#[cfg(test)]
mod tests;
