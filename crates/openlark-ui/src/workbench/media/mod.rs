//! A single source-checked media workbench for Web and native hosts.
use crate::{
    app_view::OpenLarkAppView as View,
    theme::OpenLarkTheme,
    workbench::{controls, notebooks as source_ui},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use jian_ui::prelude::*;
use openlark_core::hub::{
    self,
    media::{self, compact, stamp, Format, Lesson, Review},
    notebooks,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
mod panels;
#[cfg(test)]
mod tests;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Tab {
    #[default]
    Script,
    Story,
    Map,
    Study,
    Export,
}

#[derive(Default)]
pub struct State {
    lesson: Option<Lesson>,
    tab: Tab,
    chapter: usize,
    cue: usize,
    playing: bool,
    revealed: bool,
    answer: Option<usize>,
    expanded: BTreeSet<usize>,
    review_only: bool,
    approved: bool,
    local_only: bool,
    pending: Option<String>,
}

fn zh(v: &View) -> bool {
    v.admin_extras.locale.code().starts_with("zh")
}
fn valid(v: &View, l: &Lesson) -> bool {
    l.workspace == v.active_workspace_id
        && l.notebook == v.workbench.notebook
        && l.chapters.iter().all(|c| {
            !c.source.stale
                && v.workbench.evidence.iter().any(|e| e == &c.source)
                && (c.source.kind != "sheet" || super::studio::valid(v, &c.source))
                && notebooks::verify(&v.snapshot, l.workspace, &l.notebook, &c.source)
        })
}
fn current(v: &View) -> Option<&Lesson> {
    v.workbench
        .media
        .lesson
        .as_ref()
        .filter(|lesson| valid(v, lesson))
}

fn invalidate(v: &mut View) {
    v.workbench.media = State::default();
    v.workbench.fields.retain(|k, _| !k.starts_with("lesson-"));
}

fn older(v: &mut View) {
    invalidate(v);
    v.workbench.status = v
        .admin_extras
        .locale
        .text(
            "资料或访问权限有变，请重新检索。",
            "Sources or access changed. Search again.",
        )
        .into();
}

pub fn ensure_lesson(v: &mut View) -> Result<(), String> {
    let l = Lesson::build(
        v.active_workspace_id,
        &v.workbench.notebook,
        &v.workbench.evidence,
        v.workbench
            .media
            .lesson
            .as_ref()
            .map_or(Format::Dialogue, |l| l.format),
        zh(v),
    )?;
    install_lesson(v, l, false)
}

/// Edited narration is a script layer. Never replace the original citation,
/// reuse a media approval, or silently truncate reviewed text.
pub(super) fn ensure_edited_lesson(v: &mut View, draft: &hub::studio::Draft) -> Result<(), String> {
    let sources = draft
        .parts
        .iter()
        .map(|p| p.source.clone())
        .collect::<Vec<_>>();
    let mut lesson = Lesson::build(
        draft.workspace,
        &draft.notebook,
        &sources,
        Format::Brief,
        zh(v),
    )?;
    if lesson.chapters.len() != draft.parts.len() || !valid(v, &lesson) {
        return Err("请重新核对原始引用 · Review the original citations".into());
    }
    for (i, part) in draft.parts.iter().enumerate() {
        lesson.edit(i, &part.heading, part.text())?;
    }
    install_lesson(v, lesson, draft.audience != hub::studio::Audience::Client)?;
    v.workbench.evidence = sources;
    Ok(())
}

fn install_lesson(v: &mut View, l: Lesson, local_only: bool) -> Result<(), String> {
    if !valid(v, &l) {
        older(v);
        return Err(v.workbench.status.clone());
    }
    invalidate(v);
    v.workbench.media.local_only = local_only;
    v.workbench.media.lesson = Some(l);
    v.workbench.media.expanded.insert(0);
    v.workbench.status.clear();
    select(v, 0);
    Ok(())
}

fn can_send(v: &View, l: &Lesson) -> bool {
    !v.workbench.media.local_only && l.permits_external_voice(&v.snapshot)
}

fn search(v: &mut View) {
    let q = v.workbench.value("hub-query").trim().to_owned();
    if q.is_empty() {
        v.workbench.status = v
            .admin_extras
            .locale
            .text(
                "输入主题后检索笔记本。",
                "Enter a topic to search this notebook.",
            )
            .into();
        return;
    }
    let hits = notebooks::recall(
        &v.snapshot,
        v.active_workspace_id,
        &v.workbench.notebook,
        &q,
        media::MAX_CHAPTERS,
    );
    if hits.is_empty() {
        invalidate(v);
        v.workbench.evidence.clear();
        v.workbench.status = v
            .admin_extras
            .locale
            .text(
                "没有匹配的资料，请检查来源范围或换个关键词。",
                "No matching material. Check the scope or try another term.",
            )
            .into();
    } else {
        v.workbench.evidence = hits;
        if let Err(e) = ensure_lesson(v) {
            v.workbench.status = e;
        }
    }
}

fn select(v: &mut View, chapter: usize) {
    let Some(l) = current(v) else {
        older(v);
        return;
    };
    let Some(item) = l.chapters.get(chapter) else {
        return;
    };
    let (title, script) = (item.heading.clone(), item.script.clone());
    let cue = l
        .cues()
        .iter()
        .position(|c| c.chapter == chapter)
        .unwrap_or_default();
    v.workbench.set("lesson-title", title);
    v.workbench.set("lesson-text", script);
    let st = &mut v.workbench.media;
    st.chapter = chapter;
    st.cue = cue;
    st.playing = false;
    st.answer = None;
    st.revealed = false;
}

fn jump(v: &mut View, c: &mut Context<View>, index: usize) {
    if let Some(e) = current(v)
        .and_then(|l| l.chapters.get(index))
        .map(|item| item.source.clone())
    {
        v.workbench.media.playing = false;
        source_ui::jump(v, &e, c)
    } else {
        older(v)
    }
}

fn follow(v: &mut View, c: &mut Context<View>) {
    let Some(e) = current(v)
        .and_then(|l| l.chapters.get(v.workbench.media.chapter))
        .map(|item| item.source.clone())
    else {
        older(v);
        return;
    };
    let query = v.workbench.value("lesson-question").trim().to_owned();
    if query.is_empty() {
        v.workbench.status = v
            .admin_extras
            .locale
            .text("请输入追问内容", "Enter a follow-up question")
            .into();
        return;
    }
    v.workbench.media.playing = false;
    source_ui::follow_up(v, &e, &query, c);
}

fn edit(v: &mut View) {
    if current(v).is_none() {
        older(v);
        return;
    }
    let title = v.workbench.value("lesson-title").to_owned();
    let script = v.workbench.value("lesson-text").to_owned();
    let st = &mut v.workbench.media;
    let chapter = st.chapter;
    let Some(l) = &mut st.lesson else { return };
    if let Err(message) = l.edit(chapter, &title, &script) {
        v.workbench.status = message;
        return;
    }
    st.approved = false;
    select(v, chapter);
    v.workbench.status = v
        .admin_extras
        .locale
        .text(
            "已替换当前页，请复核讲稿。",
            "Page updated. Review the revised script.",
        )
        .into()
}

fn set_format(v: &mut View, format: Format) {
    if current(v).is_none() {
        older(v);
        return;
    }
    let st = &mut v.workbench.media;
    let chapter = st.chapter;
    if let Some(l) = &mut st.lesson {
        l.set_format(format)
    }
    st.approved = false;
    select(v, chapter);
}

fn switch(v: &mut View, tab: Tab) {
    let state = &mut v.workbench.media;
    state.playing = false;
    state.tab = tab;
    v.workbench.scroll = 0.;
    v.workbench.status.clear();
}

fn save_deck(v: &mut View, c: &mut Context<View>) {
    let Some(l) = current(v).cloned() else {
        older(v);
        return;
    };
    if !v.workbench.media.approved {
        return;
    }
    match l.save_deck(&mut v.snapshot) {
        Ok(id) => {
            v.project_changed(c);
            v.close_project(c);
            v.open_doc(id, c);
        }
        Err(error) => v.workbench.status = error,
    }
}

fn play(v: &mut View) {
    let Some(l) = current(v) else {
        older(v);
        return;
    };
    let Some(line) = l.cues().get(v.workbench.media.cue).cloned() else {
        v.workbench.media.playing = false;
        return;
    };
    if !v.workbench.media.approved || v.workbench.busy {
        return;
    }
    let data = json!({"text":line.text,"voice":line.voice,"zh":l.zh});
    if v.workbench.request("media", "speak", data) {
        v.workbench.media.playing = true;
        v.workbench.media.chapter = line.chapter;
    }
}

fn export(v: &mut View, op: &'static str) {
    let Some(l) = current(v) else {
        older(v);
        return;
    };
    if !v.workbench.media.approved || v.workbench.busy {
        return;
    }
    let cues = l.cues();
    let hash = hub::digest(&l.markdown());
    let data = match op {
        "srt" => json!({"data":STANDARD.encode(media::srt(&cues))}),
        "markdown" => json!({"data":STANDARD.encode(l.markdown())}),
        "pptx" => match l.pptx() {
            Ok(bytes) => json!({"data":STANDARD.encode(bytes)}),
            Err(e) => {
                v.workbench.status = e;
                return;
            }
        },
        "wav" | "video" | "silent" => {
            json!({"cues":cues,"zh":l.zh,"canSend":can_send(v,l)})
        }
        _ => return,
    };
    if v.workbench.request("media", op, data) {
        v.workbench.media.pending = Some(hash);
    }
}

pub fn finish(v: &mut View, op: &str, result: Result<Value, String>, _cx: &mut Context<View>) {
    if !v.workbench.open || v.workbench.section != "media" {
        v.workbench.media.playing = false;
        v.workbench.media.pending = None;
        return;
    }
    if current(v).is_none() {
        older(v);
        return;
    }
    let Ok(reply) = result else {
        v.workbench.media.playing = false;
        v.workbench.media.pending = None;
        v.workbench.status = result.unwrap_err();
        return;
    };
    let locale = v.admin_extras.locale;
    if op == "speak" {
        if !v.workbench.media.playing || !v.workbench.media.approved {
            return;
        }
        let Some(l) = v.workbench.media.lesson.as_ref() else {
            return;
        };
        let next = v.workbench.media.cue + 1;
        let cues = l.cues();
        if let Some(line) = cues.get(next) {
            if line.chapter != v.workbench.media.chapter {
                select(v, line.chapter)
            }
            v.workbench.media.cue = next;
            play(v);
        } else {
            select(v, 0);
            v.workbench.status = locale.text("讲解结束", "Lesson complete").into()
        }
        return;
    }
    let pending = v.workbench.media.pending.take();
    let Some(l) = v.workbench.media.lesson.as_mut() else {
        return;
    };
    if pending.as_ref() != Some(&hub::digest(&l.markdown())) {
        return;
    }
    if reply["saved"] != true {
        v.workbench.status = locale.text("已取消导出", "Export cancelled").into();
        return;
    }
    if let Some(value) = reply.get("durations") {
        if let Ok(ms) = serde_json::from_value::<Vec<u32>>(value.clone()) {
            l.apply_durations(&ms);
        }
    }
    v.workbench.status = locale.text("导出已完成", "Export complete").into()
}

struct Ui<'a> {
    v: &'a View,
    t: OpenLarkTheme,
    e: Entity<View>,
    w: f32,
    win: &'a Window,
}

impl Ui<'_> {
    fn tr(&self, zh: &'static str, en: &'static str) -> &'static str {
        self.v.admin_extras.locale.text(zh, en)
    }
    fn btn(
        &self,
        id: &str,
        label: &str,
        primary: bool,
        action: impl Fn(&mut View, &mut Context<View>) + 'static,
    ) -> Div {
        controls::button(
            &format!("lesson-{id}"),
            label,
            primary,
            self.t,
            self.e.clone(),
            action,
        )
    }
    fn link(
        &self,
        id: &str,
        label: &str,
        selected: bool,
        action: impl Fn(&mut View, &mut Context<View>) + 'static,
    ) -> Div {
        controls::link(
            &format!("lesson-{id}"),
            label,
            selected,
            self.t,
            self.e.clone(),
            action,
        )
    }
    fn option(
        &self,
        id: &str,
        label: &str,
        selected: bool,
        action: impl Fn(&mut View, &mut Context<View>) + 'static,
    ) -> Div {
        self.link(id, label, selected, action)
            .px(10.)
            .rounded(8.)
            .when(selected, |d| d.bg(self.t.active_bg))
    }
    fn line(&self) -> Div {
        div().w_full().h(1.).flex_shrink_0().bg(self.t.kit.border)
    }
    fn section(&self, icon: crate::icons::SvgIcon, title: &str) -> Div {
        self.row()
            .gap(10.)
            .child(
                h_flex()
                    .w(30.)
                    .h(30.)
                    .items_center()
                    .justify_center()
                    .rounded(8.)
                    .bg(self.t.active_bg)
                    .child(icon),
            )
            .child(controls::caption(title, 15., 650, self.t.kit.text_primary))
    }
    fn subview(&self, w: f32) -> Ui<'_> {
        Ui {
            v: self.v,
            t: self.t,
            e: self.e.clone(),
            w,
            win: self.win,
        }
    }
    fn columns(&self) -> (Div, Ui<'_>, Ui<'_>) {
        let wide = self.w >= 820.;
        let left = if wide { (self.w - 16.) * 0.54 } else { self.w };
        let right = if wide { self.w - 16. - left } else { self.w };
        let panels = if wide {
            h_flex().items_start().w_full().min_w(0.).flex_shrink_0()
        } else {
            self.col()
        };
        (panels.gap(16.), self.subview(left), self.subview(right))
    }
    fn row(&self) -> Div {
        h_flex()
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .gap(8.)
            .items_center()
            .flex_shrink_0()
    }
    fn col(&self) -> Div {
        v_flex().w_full().min_w(0.).gap(10.).flex_shrink_0()
    }
    fn card(&self) -> Div {
        self.col()
            .rounded(12.)
            .border_1()
            .border_color(self.t.kit.border)
            .bg(self.t.surface_card)
            .gap(14.)
            .p(18.)
    }
    fn label(&self, text: &str, size: f32, ink: Color, weight: u16) -> Div {
        // The wrapping helper counts a CJK glyph as two units. Give dense
        // Chinese paragraphs their full line width before wrapping punctuation.
        let units = if text.chars().take(80).filter(|ch| !ch.is_ascii()).count() >= 8 {
            0.54
        } else {
            0.64
        };
        let chars = ((self.w - 64.).max(90.) / (size * units)) as usize;
        crate::text_wrap::wrapped_text(text, chars, size, ink, weight)
    }
    fn small(&self, text: &str) -> Div {
        self.label(text, 13., self.t.kit.text_secondary, 450)
    }
    fn title(&self, text: &str) -> Div {
        self.label(text, 16., self.t.kit.text_primary, 650)
    }
    fn field(&self, id: &str, placeholder: &str) -> Div {
        controls::input(id, placeholder, self.t, self.e.clone(), self.win, self.v)
    }
}

#[inline(never)]
pub fn render(
    v: &View,
    t: OpenLarkTheme,
    e: Entity<View>,
    w: f32,
    win: &Window,
    _cx: &mut Context<View>,
) -> Div {
    let ui = Ui { v, t, e, w, win };
    use crate::icons;
    let k = t.kit;
    let scope = notebooks::list(&v.snapshot, v.active_workspace_id)
        .into_iter()
        .find(|(id, _)| id == &v.workbench.notebook)
        .map(|(_, label)| label)
        .unwrap_or_else(|| ui.tr("当前工作区", "Workspace").into());
    let field = ui
        .field(
            "hub-query",
            ui.tr("输入学习主题或关键词", "Topic or keywords"),
        )
        .border_color(t.surface_card);
    let mut command = ui.row().gap(9.);
    if w >= 760. {
        command = command
            .child(icons::search(18., k.text_secondary))
            .child(div().min_w(0.).flex_1().child(field))
            .child(div().w(1.).h(18.).bg(k.border));
    } else {
        command = command.child(field);
    }
    command = command
        .child(icons::wiki(16., k.text_secondary))
        .child(ui.link(
            "source",
            &compact(&scope, if w >= 950. { 18 } else { 10 }),
            false,
            |v, c| v.go_project("notebooks", c),
        ))
        .child(ui.link(
            "use",
            ui.tr("使用已选依据", "Use selection"),
            true,
            |v, _| {
                if let Err(msg) = ensure_lesson(v) {
                    v.workbench.status = msg
                }
            },
        ))
        .child(ui.btn(
            "search",
            ui.tr("生成讲稿", "Build lesson"),
            true,
            |v, _| search(v),
        ));
    let root = ui.col().gap(16.).child(
        ui.card()
            .px(16.)
            .py(10.)
            .border_color(t.callout_border)
            .child(command),
    );
    let Some(l) = current(v) else {
        let mut start=ui.card().p(22.).gap(16.)
            .child(ui.section(icons::play(17.,k.accent),if v.workbench.media.lesson.is_some(){
                ui.tr("资料已变化，请重新检索","Sources changed. Search again.")
            }else{ui.tr("从原文开始一节课","Start a lesson from your sources")}))
            .child(ui.small(ui.tr("输入主题或从笔记本选取资料。核对讲稿后，再播放或导出。","Search a topic or choose notebook sources. Review the script before playback or export.")))
            .child(ui.line());
        let wide = w >= 790.;
        let part = if wide { (w - 80.) / 3. } else { w - 48. };
        let mut ideas = if wide {
            h_flex().w_full().items_start().gap(16.)
        } else {
            ui.col()
        };
        for (icon, label, desc) in [
            (
                icons::comment(20., k.accent),
                ui.tr("讲解与对谈", "Narration"),
                ui.tr(
                    "短讲、双人对谈和批判性讨论，逐句核对原文。",
                    "Briefs, dialogues and critiques with sources.",
                ),
            ),
            (
                icons::image_cover(20., t.memory_accent),
                ui.tr("编辑分镜", "Storyboards"),
                ui.tr(
                    "逐章修改标题和旁白，另存为演示稿。",
                    "Edit any chapter and save as a presentation.",
                ),
            ),
            (
                icons::network(20., t.status_done_fg),
                ui.tr("脑图与练习", "Guided practice"),
                ui.tr(
                    "沿着概念关联答题，回看错题和修订记录。",
                    "Follow connections and review missed questions.",
                ),
            ),
        ] {
            ideas = ideas.child(
                ui.col()
                    .w(part)
                    .flex_shrink_0()
                    .gap(9.)
                    .child(ui.row().child(icon).child(controls::caption(
                        label,
                        15.,
                        600,
                        k.text_primary,
                    )))
                    .child(ui.subview(part + 60.).small(desc)),
            );
        }
        start = start.child(ideas);
        return root.child(start);
    };
    let mut tabs = ui.row().gap(if w < 520. { 3. } else { 16. });
    for (id, label, tab) in [
        ("script", ui.tr("讲稿与播放", "Script"), Tab::Script),
        ("story", ui.tr("分镜", "Storyboard"), Tab::Story),
        ("map", ui.tr("脑图", "Mind map"), Tab::Map),
        ("study", ui.tr("闪卡与练习", "Study"), Tab::Study),
        ("export", ui.tr("导出", "Export"), Tab::Export),
    ] {
        tabs = tabs.child(controls::tab(
            &format!("lesson-{id}"),
            label,
            v.workbench.media.tab == tab,
            t,
            ui.e.clone(),
            move |v, _| switch(v, tab),
        ))
    }
    let body = match v.workbench.media.tab {
        Tab::Script => ui.script(l),
        Tab::Story => ui.story(l),
        Tab::Map => ui.map(l),
        Tab::Study => ui.study(l),
        Tab::Export => ui.export_panel(l),
    };
    root.child(ui.col().gap(0.).child(tabs).child(ui.line()))
        .child(body)
}
