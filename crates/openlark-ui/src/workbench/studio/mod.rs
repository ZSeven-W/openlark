//! Shared Web/native research studio. The working selection, query, excluded
//! references, manual edits and review approval are session-scoped.
use crate::{
    app_view::OpenLarkAppView as View,
    theme::OpenLarkTheme as Theme,
    workbench::{controls, delivery, media, notebooks as notebook_ui},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use jian_ui::prelude::*;
use openlark_core::{
    hub::{
        notebooks as nb,
        studio::{self, short, Audience, Draft, FileFormat, Kind, Projection, Target},
        Evidence,
    },
    WorkspaceSnapshot,
};
use serde_json::{json, Value};
use std::collections::{BTreeSet, VecDeque};

mod panels;
mod review;
#[cfg(test)]
mod tests;
mod widgets;

type Ctx<'a> = Context<'a, View>;
const EDIT: &str = "studio-revision";
const QUERY: &str = "hub-query";
const PAGE: usize = 4;

#[derive(Default)]
pub struct State {
    workspace: u64,
    notebook: String,
    omitted: BTreeSet<String>,
    conversation: VecDeque<(String, Vec<Evidence>)>,
    draft: Option<Draft>,
    approved: Option<String>,
    editing: Option<usize>,
    source_page: usize,
    section_page: usize,
    audience: Audience,
    kind: Kind,
    history: bool,
    pending_discard: bool,
    preview_page: usize,
}

fn tr(v: &View, zh: &'static str, en: &'static str) -> &'static str {
    v.admin_extras.locale.text(zh, en)
}
fn english(v: &View) -> bool {
    !v.admin_extras.locale.code().starts_with("zh")
}

fn bind(v: &mut View) {
    if !in_scope(v) {
        v.workbench.set(EDIT, "");
        v.workbench.studio = State {
            workspace: v.active_workspace_id,
            notebook: v.workbench.notebook.clone(),
            ..Default::default()
        };
    }
}
fn in_scope(v: &View) -> bool {
    let st = &v.workbench.studio;
    st.workspace == v.active_workspace_id && st.notebook == v.workbench.notebook
}

/// Another panel can replace the shared evidence while a preview is open.
/// Always return to source selection and require a fresh export review.
pub(super) fn enter(v: &mut View) {
    bind(v);
    let w = &mut v.workbench;
    let st = &mut w.studio;
    st.approved = None;
    st.history = false;
    st.pending_discard = false;
    st.source_page = 0;
    st.omitted
        .retain(|id| w.evidence.iter().any(|e| &e.id == id));
    if w.evidence.iter().any(|e| w.codegraph.current(e)) {
        st.audience = Audience::Research;
    }
    // Drop only fully generated material from a different selection. Keep
    // manual edits and old revisions so they can be reviewed individually.
    if !w.evidence.is_empty()
        && st.editing.is_none()
        && st.draft.as_ref().is_some_and(|draft| {
            draft
                .parts
                .iter()
                .all(|p| p.manual.is_none() && !w.evidence.iter().any(|e| e.id == p.source.id))
        })
    {
        st.draft = None;
        st.section_page = 0;
    }
}

pub(super) fn valid(v: &View, e: &Evidence) -> bool {
    if e.kind == "sheet" {
        let mut fields = e.locator.split('@').next().unwrap_or_default().split(':');
        if fields.next() != Some("cell") {
            return false;
        }
        let mut coordinate = || fields.next()?.parse::<usize>().ok();
        let (Some(tab), Some(row), Some(col)) = (coordinate(), coordinate(), coordinate()) else {
            return false;
        };
        if !delivery::studio_cell_visible(v, e.doc_id, tab, row, col) {
            return false;
        }
    }
    !e.stale
        && (v.workbench.codegraph.current(e)
            || nb::verify(&v.snapshot, v.active_workspace_id, &v.workbench.notebook, e))
}
fn jump(v: &mut View, e: &Evidence, c: &mut Ctx) {
    if !valid(v, e) {
        expired(v);
        return;
    }
    if v.workbench.codegraph.current(e) {
        v.go_project("codegraph", c)
    } else {
        notebook_ui::jump(v, e, c)
    }
}
fn expired(v: &mut View) {
    v.workbench.studio.approved = None;
    v.workbench.status = tr(
        v,
        "来源或授权已变化，请重新核对。",
        "Sources or permissions changed. Review again.",
    )
    .into();
}
fn book_label(v: &View) -> String {
    if v.workbench.notebook.is_empty() {
        return tr(v, "当前工作区", "Workspace").into();
    }
    nb::list(&v.snapshot, v.active_workspace_id)
        .into_iter()
        .find(|(k, _)| k == &v.workbench.notebook)
        .map(|(_, n)| n)
        .unwrap_or_else(|| tr(v, "不可用", "Unavailable").into())
}

fn selected(v: &View) -> Vec<Evidence> {
    v.workbench
        .evidence
        .iter()
        .filter(|e| (!in_scope(v) || !v.workbench.studio.omitted.contains(&e.id)) && valid(v, e))
        .take(studio::MAX_REFERENCES)
        .cloned()
        .collect()
}

fn ask(v: &mut View, follow: bool) {
    bind(v);
    let q = v
        .workbench
        .value(QUERY)
        .trim()
        .chars()
        .take(480)
        .collect::<String>();
    if q.is_empty() {
        v.workbench.status = tr(v, "输入问题或关键词。", "Enter a question or keywords.").into();
        return;
    }
    let prior = selected(v);
    if follow && prior.is_empty() {
        expired(v);
        return;
    }
    let mut hits = nb::recall(
        &v.snapshot,
        v.active_workspace_id,
        &v.workbench.notebook,
        &q,
        48,
    );
    if follow {
        hits.retain(|entry| {
            prior.iter().any(|e| {
                if entry.doc_id != 0 {
                    e.doc_id == entry.doc_id
                } else {
                    entry.id == e.id || (entry.revision == e.revision && entry.title == e.title)
                }
            })
        });
        let words = q.to_lowercase();
        hits.extend(
            prior
                .iter()
                .filter(|e| {
                    v.workbench.codegraph.current(e)
                        && words.split_whitespace().any(|x| {
                            format!("{} {}", e.title, e.snippet)
                                .to_lowercase()
                                .contains(x)
                        })
                })
                .cloned(),
        );
    }
    hits.truncate(studio::MAX_REFERENCES);
    let state = &mut v.workbench.studio;
    state.source_page = 0;
    state.omitted.clear();
    state.conversation.push_front((q, hits.clone()));
    state.conversation.truncate(6);
    state.approved = None;
    v.workbench.evidence = hits;
    v.workbench.status = if v.workbench.evidence.is_empty() {
        tr(
            v,
            "缺少可核验的依据。请扩大范围或补充资料。",
            "Insufficient evidence. Broaden the scope or add sources.",
        )
        .into()
    } else {
        String::new()
    };
    v.workbench.scroll = 0.;
}

fn make(v: &mut View) {
    bind(v);
    let st = &v.workbench.studio;
    if !st.pending_discard
        && (st.editing.is_some()
            || st
                .draft
                .as_ref()
                .is_some_and(|d| d.parts.iter().any(|p| p.manual.is_some())))
    {
        v.workbench.studio.pending_discard = true;
        return;
    }
    let hits = selected(v);
    let draft = Draft::build(
        &v.snapshot,
        v.active_workspace_id,
        &v.workbench.notebook,
        &hits,
        st.kind,
        st.audience,
        english(v),
    );
    if draft.parts.is_empty() {
        v.workbench.status = if hits.is_empty() {
            tr(
                v,
                "请选择至少一条可用的依据。",
                "Select at least one current excerpt.",
            )
        } else if st.audience == Audience::Client {
            tr(
                v,
                "仅使用允许外发的纯文本。请选外部评审笔记本里的可见段落。",
                "Select visible text from an external-review notebook.",
            )
        } else {
            tr(
                v,
                "没有可用于此受众的可见文字，请检查笔记本范围。",
                "No visible text for this audience. Check notebook scope.",
            )
        }
        .into();
        return;
    }
    v.workbench.set(EDIT, "");
    let st = &mut v.workbench.studio;
    st.pending_discard = false;
    st.draft = Some(draft);
    st.approved = None;
    st.editing = None;
    st.section_page = 0;
    v.workbench.status.clear();
}

fn start_edit(v: &mut View, index: usize) {
    if !in_scope(v) {
        expired(v);
        return;
    }
    let Some(part) = v
        .workbench
        .studio
        .draft
        .as_ref()
        .and_then(|d| d.parts.get(index))
    else {
        return;
    };
    if !valid(v, &part.source) {
        expired(v);
        return;
    }
    let body = part.text().to_owned();
    v.workbench.set(EDIT, body);
    v.workbench.studio.editing = Some(index);
    v.workbench.studio.approved = None;
}
fn apply(v: &mut View, index: usize) {
    let Some(part) = v
        .workbench
        .studio
        .draft
        .as_ref()
        .and_then(|d| d.parts.get(index))
    else {
        return;
    };
    if !in_scope(v) || !valid(v, &part.source) || v.workbench.studio.editing != Some(index) {
        expired(v);
        return;
    }
    let value = v.workbench.value(EDIT).to_owned();
    let Some(part) = v
        .workbench
        .studio
        .draft
        .as_mut()
        .and_then(|d| d.parts.get_mut(index))
    else {
        return;
    };
    if let Err(s) = part.edit(&value) {
        v.workbench.status = s;
        return;
    }
    v.workbench.studio.editing = None;
    v.workbench.studio.pending_discard = false;
    v.workbench.set(EDIT, "");
    v.workbench.status.clear();
}

fn refresh(v: &mut View, index: usize, item: &Evidence, keep: bool) {
    if !in_scope(v) || !valid(v, item) {
        expired(v);
        return;
    }
    let Some(d) = v.workbench.studio.draft.as_mut() else {
        return;
    };
    if let Err(message) = d.revise(&v.snapshot, index, item, keep) {
        v.workbench.status = message;
        return;
    }
    if let Some(hit) = v.workbench.evidence.iter_mut().find(|e| e.id == item.id) {
        hit.clone_from(item)
    }
    v.workbench.studio.editing = None;
    v.workbench.studio.approved = None;
    v.workbench.set(EDIT, "");
    v.workbench.status.clear();
}

fn draft_selected(v: &View, d: &Draft) -> bool {
    d.parts.iter().all(|p| {
        !v.workbench.studio.omitted.contains(&p.source.id)
            && v.workbench
                .evidence
                .iter()
                .any(|e| e.id == p.source.id && e.revision == p.source.revision)
    })
}

fn preview(v: &View) -> Result<Projection, String> {
    let st = &v.workbench.studio;
    if !in_scope(v) || st.editing.is_some() {
        return Err(tr(v, "请先完成段落编辑。", "Finish the edit first.").into());
    }
    let d = st.draft.as_ref().ok_or("Draft unavailable")?;
    if d.kind != st.kind || d.audience != st.audience {
        return Err(tr(
            v,
            "设置有变，请先重新整理。",
            "Settings changed. Regenerate the draft.",
        )
        .into());
    }
    if !draft_selected(v, d) {
        return Err(tr(
            v,
            "选材已变，请重新整理或恢复原选择。",
            "Source selection changed. Regenerate or restore the selection.",
        )
        .into());
    }
    d.project(&v.snapshot, |e| valid(v, e))
}
fn approve(v: &mut View) {
    match preview(v) {
        Ok(report) => {
            let st = &mut v.workbench.studio;
            st.approved = Some(report.fingerprint());
            st.preview_page = 0;
            v.workbench.scroll = 0.;
            v.workbench.status.clear();
        }
        Err(msg) => v.workbench.status = msg,
    }
}
fn approved(v: &View) -> Option<Projection> {
    let report = preview(v).ok()?;
    let digest = v.workbench.studio.approved.as_ref()?;
    (*digest == report.fingerprint()).then_some(report)
}

fn commit(v: &mut View, c: &mut Ctx, target: Target) {
    let Some(copy) = approved(v) else {
        expired(v);
        return;
    };
    let Some(d) = v.workbench.studio.draft.as_ref() else {
        return;
    };
    let graph = &v.workbench.codegraph;
    let validate = |s: &WorkspaceSnapshot, e: &Evidence| {
        graph.current(e) || nb::verify(s, d.workspace, &d.notebook, e)
    };
    match d.commit(&mut v.snapshot, &copy.fingerprint(), target, validate) {
        Err(msg) => v.workbench.status = msg,
        Ok(id) => {
            v.workbench.studio.approved = None;
            v.project_changed(c);
            if target == Target::Delivery {
                delivery::prepare_studio(v, id, c)
            } else {
                v.close_project(c);
                v.open_doc(id, c);
            }
        }
    }
}

fn export(v: &mut View, f: FileFormat) {
    let Some(report) = approved(v) else {
        expired(v);
        return;
    };
    let blob = match report.export(f) {
        Ok(file) => file,
        Err(msg) => {
            v.workbench.status = msg;
            return;
        }
    };
    if !v.workbench.request(
        "studio",
        "save",
        json!({"bytes":STANDARD.encode(blob.bytes),"format":f.suffix()}),
    ) {
        v.workbench.status = tr(v, "请等待上一步完成", "Wait for the previous request").into();
    }
}
pub fn finish(v: &mut View, _op: &str, result: Result<Value, String>, _cx: &mut Ctx) {
    v.workbench.status = match result {
        Ok(val) if val["saved"] == true => tr(
            v,
            "已将成果交给系统保存。",
            "Sent to the system for saving.",
        )
        .into(),
        Ok(_) => tr(v, "已取消保存。", "Save cancelled.").into(),
        Err(s) => s,
    }
}
fn handoff(v: &mut View, c: &mut Ctx) {
    if approved(v).is_none() {
        expired(v);
        return;
    }
    let Some(d) = v.workbench.studio.draft.clone() else {
        return;
    };
    if d.parts
        .iter()
        .any(|p| v.workbench.codegraph.current(&p.source))
    {
        v.workbench.status = tr(
            v,
            "本地代码须先另存为文档并选为来源。",
            "Save local code as a document and select it as a source first.",
        )
        .into();
        return;
    }
    match media::ensure_edited_lesson(v, &d) {
        Ok(()) => v.go_project("media", c),
        Err(s) => v.workbench.status = s,
    }
}

pub fn render(v: &View, t: Theme, e: Entity<View>, w: f32, win: &Window, _cx: &mut Ctx) -> Div {
    let empty = State::default();
    let st = if in_scope(v) {
        &v.workbench.studio
    } else {
        &empty
    };
    let panel = widgets::Ui {
        v,
        t,
        e,
        w,
        win,
        st,
    };
    if st.approved.is_some() {
        panel.review()
    } else if st.history {
        panel.history()
    } else {
        panel.panes()
    }
}
