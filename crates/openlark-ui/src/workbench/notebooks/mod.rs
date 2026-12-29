//! Project notebooks and extractive, versioned research for Web and Desktop.
//! No model call is made when asking a question. File bytes stay in a private
//! preview until explicitly committed. Network operations require a separate click.
use super::controls;
use crate::{app_view::OpenLarkAppView as View, theme::OpenLarkTheme as Theme};
use jian_ui::prelude::*;
use openlark_core::{
    formats::SourceFile,
    hub::{
        self, notebooks as nb,
        notebooks::{Answer, Book, Library, Outcome},
        Evidence,
    },
};
use serde_json::{json, Value};
mod gaps;
mod library;
mod repair;
mod research;
#[cfg(test)]
mod tests;

type Action = Entity<View>;
type Ctx<'a> = Context<'a, View>;

#[derive(Default, PartialEq, Eq, Copy, Clone)]
enum Tab {
    #[default]
    Ask,
    Sources,
    Saved,
}

#[derive(Default)]
pub struct State {
    tab: Tab,
    new_book: bool,
    audience: usize,
    picker: bool,
    issues_only: bool,
    import: bool,
    offset: usize,
    opened: Option<String>,
    preview: Vec<SourceFile>,
    parse: Option<nb::ImportTask>,
    warnings: Vec<String>,
    pending: Option<(u64, String, String, String)>,
    inspect: Option<Evidence>,
    reading: usize,
    answer_book: String,
    pub answer: Option<Answer>,
    updating: Option<u64>,
    focus: Option<Evidence>,
    consent: Option<Consent>,
}

struct Consent {
    source: String,
    revision: String,
    address: String,
    title: String,
}

fn tr(v: &View, cn: &'static str, en: &'static str) -> &'static str {
    v.admin_extras.locale.text(cn, en)
}
fn row() -> Div {
    h_flex().w_full().gap(7.).items_center().flex_wrap()
}
fn col() -> Div {
    v_flex().min_w(0.).w_full().gap(9.)
}
fn short(s: &str, n: usize) -> String {
    let mut chars = s.chars();
    let mut title = chars
        .by_ref()
        .take(n)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>();
    if chars.next().is_some() {
        title.push('…')
    }
    title
}

struct Frame<'a> {
    v: &'a View,
    t: Theme,
    e: Action,
    w: f32,
    win: &'a Window,
}

impl Frame<'_> {
    fn l(&self, cn: &'static str, en: &'static str) -> &'static str {
        tr(self.v, cn, en)
    }
    fn state(&self) -> &State {
        &self.v.workbench.notebooks
    }
    fn key(&self) -> &str {
        &self.v.workbench.notebook
    }
    fn workspace(&self) -> u64 {
        self.v.active_workspace_id
    }
    fn button(
        &self,
        id: &str,
        l: &str,
        primary: bool,
        f: impl Fn(&mut View, &mut Ctx) + 'static,
    ) -> Div {
        controls::button(id, l, primary, self.t, self.e.clone(), f)
    }
    fn input(&self, key: &str, placeholder: &str) -> Div {
        controls::input(key, placeholder, self.t, self.e.clone(), self.win, self.v)
    }
    fn panel(&self) -> Div {
        col()
            .p(16.)
            .rounded(12.)
            .border_1()
            .border_color(self.t.border_subtle)
            .bg(self.t.kit.surface)
    }
    fn note(&self, body: &str) -> Div {
        self.wrap(body, self.w - 56., 12.5, self.t.kit.text_secondary, 440)
    }
    fn wrap(&self, s: &str, w: f32, size: f32, c: Color, weight: u16) -> Div {
        crate::text_wrap::wrapped_text(s, (w / (size * 0.63)).max(10.) as usize, size, c, weight)
    }
    fn label(&self, s: &str) -> Div {
        div().child(
            text(short(s, ((self.w - 55.) / 16.).max(10.) as usize))
                .size(15.)
                .weight(620)
                .color(self.t.kit.text_primary),
        )
    }
    fn badge(&self, s: &str) -> Div {
        h_flex()
            .h(24.)
            .items_center()
            .px(8.)
            .rounded(6.)
            .bg(self.t.active_bg)
            .child(
                text(s.to_string())
                    .size(11.5)
                    .weight(540)
                    .color(self.t.kit.accent),
            )
    }
    fn scope(&self, name: &str) -> &'static str {
        match name {
            "team" => self.l("项目组", "Team"),
            "external" => self.l("外部评审", "External review"),
            _ => self.l("个人", "Private"),
        }
    }
    fn pager(&self, len: usize, step: usize) -> Div {
        let at = self.state().offset;
        row()
            .when(at > 0, |d| {
                d.child(self.button("nb-prev", "←", false, move |v, _| {
                    v.workbench.notebooks.offset = at.saturating_sub(step)
                }))
            })
            .child(self.badge(&format!("{}/{}", (at + 1).min(len), len)))
            .when(at + step < len, |d| {
                d.child(self.button("nb-next", "→", false, move |v, _| {
                    v.workbench.notebooks.offset = at + step
                }))
            })
    }
}

fn select(v: &mut View, id: &str) {
    let w = &mut v.workbench;
    w.notebook = id.to_owned();
    w.notebooks = State::default();
    w.status.clear();
    w.evidence.clear();
    w.scroll = 0.;
    for field in [
        "hub-query",
        "nb-q",
        "nb-url",
        "nb-service",
        "nb-service-key",
        "nb-title",
        "nb-folder",
        "nb-filter",
        "nb-owner",
        "nb-due",
    ] {
        w.set(field, "")
    }
}
fn change_tab(v: &mut View, tab: Tab) {
    v.workbench.notebooks.tab = tab;
    v.workbench.notebooks.inspect = None;
    v.workbench.notebooks.offset = 0;
    v.workbench.notebooks.consent = None;
    v.workbench.scroll = 0.;
    v.workbench.status.clear();
    v.workbench.set("nb-service-key", "");
}
fn edit_book(v: &mut View, f: impl FnOnce(&View, &mut Book) -> Outcome<()>) -> Outcome<()> {
    let w = v.active_workspace_id;
    let mut lib: Library = hub::try_load(&v.snapshot, w, "notebooks")?;
    let book = lib.get_mut(&v.workbench.notebook)?;
    f(v, book)?;
    lib.write(&mut v.snapshot, w)?;
    v.workbench.evidence.clear();
    v.workbench.notebooks.answer = None;
    v.workbench.notebooks.focus = None;
    v.workbench.notebooks.inspect = None;
    v.workbench.notebooks.consent = None;
    v.workbench.status.clear();
    Ok(())
}

fn invalid(v: &mut View) {
    v.workbench.status = tr(
        v,
        "来源或授权已变化，请重新检索。",
        "Source changed or access expired. Search again.",
    )
    .into();
    v.workbench.evidence.clear();
    v.workbench.notebooks.answer = None;
    v.workbench.notebooks.inspect = None;
}

pub fn jump(v: &mut View, e: &Evidence, cx: &mut Ctx) {
    let Some((edition, at)) =
        nb::paragraph(&v.snapshot, v.active_workspace_id, &v.workbench.notebook, e)
    else {
        invalid(v);
        cx.notify();
        return;
    };
    if e.doc_id > 0 && !e.stale {
        v.close_project(cx);
        let loc = e.locator.split('@').next().unwrap_or("");
        v.visit_evidence(e.doc_id, loc, cx);
        if let Some(node) = loc.strip_prefix("node:") {
            v.select_board_node(Some(node.to_string()), None);
        }
        if let Some(record) = loc
            .strip_prefix("record:")
            .and_then(|v| v.parse::<u64>().ok())
        {
            if let Some(ix) = v
                .snapshot
                .bases
                .iter()
                .find(|b| b.doc_id == e.doc_id)
                .and_then(|b| b.records.iter().position(|r| r.id == record))
            {
                v.selected_base_row = ix;
                v.base_extras.inspected_record_id = Some(record);
            }
        }
    } else {
        v.go_project("notebooks", cx);
        let n = &mut v.workbench.notebooks;
        n.inspect = Some(e.clone());
        n.reading = at.min(edition.rows.len().saturating_sub(1));
    }
    cx.notify()
}

pub fn follow_up(v: &mut View, source: &Evidence, question: &str, cx: &mut Ctx) {
    if !nb::verify(
        &v.snapshot,
        v.active_workspace_id,
        &v.workbench.notebook,
        source,
    ) {
        invalid(v);
        cx.notify();
        return;
    }
    v.go_project("notebooks", cx);
    change_tab(v, Tab::Ask);
    v.workbench.set("hub-query", question);
    v.workbench.notebooks.focus = Some(source.clone());
    if !question.trim().is_empty() {
        research::search(v, None)
    }
    cx.notify();
}

fn request(v: &mut View, op: &str, data: Value, src: &str, rev: &str) {
    let w = &mut v.workbench;
    if w.request("notebooks", op, data) {
        w.notebooks.pending = Some((
            v.active_workspace_id,
            w.notebook.clone(),
            src.into(),
            rev.into(),
        ));
    }
}

#[derive(serde::Deserialize)]
struct Incoming {
    files: Vec<SourceFile>,
    #[serde(default)]
    errors: Vec<String>,
}

pub fn finish(v: &mut View, op: &str, result: Outcome<Value>, cx: &mut Ctx) {
    let Some((workspace, book, source, revision)) = v.workbench.notebooks.pending.take() else {
        return;
    };
    if workspace != v.active_workspace_id || book != v.workbench.notebook {
        return;
    }
    let action = || -> Outcome<()> {
        let value = result?;
        match op {
            "capture" | "files" | "folder" => {
                let files: Incoming =
                    serde_json::from_value(value).map_err(|_| "Invalid file selection")?;
                let total = files
                    .files
                    .iter()
                    .map(|item| item.data.len())
                    .sum::<usize>();
                if total > nb::MAX_IMPORT || files.files.len() > nb::MAX_SOURCES {
                    return Err(tr(
                        v,
                        "请分批添加，每次最多 20 MiB、512 个文件。",
                        "Limit each batch to 20 MiB and 512 files.",
                    )
                    .into());
                }
                let n = &mut v.workbench.notebooks;
                n.preview = files.files;
                n.warnings = files.errors;
                if n.preview.is_empty() {
                    v.workbench.status =
                        tr(v, "没有选择可用的文件。", "No supported files selected.").into()
                }
            }
            "recognize" => {
                nb::recognize(
                    &mut v.snapshot,
                    workspace,
                    &book,
                    &source,
                    &revision,
                    &value,
                )?;
                v.workbench.evidence.clear();
                v.workbench.notebooks.answer = None;
                v.workbench.status = tr(v, "已添加识别文本。", "Recognition complete.").into();
            }
            "save" | "play" => {}
            _ => return Err("Unsupported action".into()),
        }
        Ok(())
    };
    if let Err(err) = action() {
        v.workbench.status = err
    }
    cx.notify();
}

#[inline(never)]
pub fn render(v: &View, t: Theme, e: Action, w: f32, win: &Window, _cx: &mut Ctx) -> Div {
    let f = Frame { v, t, e, w, win };
    let lib = Library::read(&v.snapshot, v.active_workspace_id);
    let key = f.key();
    let chosen = lib.get(key).ok();
    if let Some(ev) = &f.state().inspect {
        return f.reader(ev);
    }
    let mut section = row().child(f.button(
        "nb-workspace",
        f.l("当前工作区", "Workspace"),
        key.is_empty(),
        |v, _| select(v, ""),
    ));
    for book in &lib.books {
        let id = book.id.clone();
        section = section.child(f.button(
            &format!("nb-select-{id}"),
            &short(&book.name, 16),
            id == key,
            move |v, _| select(v, &id),
        ));
    }
    section = section.child(f.button(
        "nb-new",
        f.l("＋ 新建笔记本", "＋ Notebook"),
        false,
        |v, _| v.workbench.notebooks.new_book = !v.workbench.notebooks.new_book,
    ));
    let mut out = col().id("nb-root").gap(14.).child(section);
    if f.state().new_book {
        out = out.child(f.creator())
    }
    if !key.is_empty() && chosen.is_none() {
        return out.child(f.note(f.l(
            "此笔记本不可用，请切换来源。",
            "Choose an available notebook.",
        )));
    }
    let mut tabs = row();
    for (id, name, tab) in [
        ("nb-ask-tab", f.l("有据问答", "Ask"), Tab::Ask),
        ("nb-sources-tab", f.l("管理来源", "Sources"), Tab::Sources),
        ("nb-saved-tab", f.l("研究笔记", "Saved notes"), Tab::Saved),
    ] {
        tabs = tabs.child(f.button(id, name, tab == f.state().tab, move |v, _| {
            change_tab(v, tab)
        }));
    }
    if let Some(b) = chosen {
        tabs = tabs.child(f.badge(f.scope(&b.scope)))
    }
    out.child(tabs).child(match f.state().tab {
        Tab::Ask => f.ask(chosen),
        Tab::Sources => f.sources(chosen),
        Tab::Saved => f.saved(&lib),
    })
}

pub fn poll(v: &mut View, cx: &mut Ctx) -> bool {
    if v.workbench.notebooks.parse.is_none() {
        return false;
    }
    library::advance(v);
    cx.notify();
    true
}
