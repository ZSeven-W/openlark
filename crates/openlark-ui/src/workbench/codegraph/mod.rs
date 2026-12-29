//! Code graph for the shared Web and desktop workbench. Source files and the
//! permission projection live inside this account's in-memory workbench.
use super::controls;
use crate::{app_view::OpenLarkAppView as View, theme::OpenLarkTheme};
use jian_ui::prelude::*;
use openlark_core::hub::{
    codegraph::{Batch, Change, Graph, History, Kind, Relation},
    Evidence,
};
use serde_json::{json, Value};

mod diagram;
pub(super) mod graph_ink;
mod panels;
#[cfg(test)]
mod tests;

type Ctx<'a> = Context<'a, View>;
#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Neighbors,
    Path,
    Impact,
    Diff,
    Boundary,
}
#[derive(Default)]
pub struct State {
    history: History,
    graph: Graph,
    revision: usize,
    base: Option<usize>,
    omitted: Vec<String>,
    mode: Mode,
    selected: usize,
    anchor: Option<usize>,
    source: Option<(String, usize)>,
    reviewed: Vec<Evidence>,
    confirmed_only: bool,
    annotation: usize,
    coverage_request: Option<String>,
    page: usize,
    search_page: usize,
}
impl State {
    /// Only material from the exact reviewed, local selection is valid.
    pub fn current(&self, e: &Evidence) -> bool {
        e.kind == "code"
            && e.audience == "private"
            && !e.stale
            && self.graph.revision() == e.revision
            && self.reviewed.iter().any(|proof| proof == e)
    }
    fn refresh(&mut self, i: usize) {
        self.revision = i;
        self.set_base(self.history.previous(i));
    }
    fn set_base(&mut self, base: Option<usize>) {
        let Some(snapshot) = self.history.get(self.revision) else {
            return;
        };
        self.base = base;
        self.graph = snapshot.compared_graph(base.and_then(|i| self.history.get(i)), |p| {
            !omitted(&self.omitted, p)
        });
        self.selected = self
            .graph
            .nodes
            .iter()
            .filter(|n| n.kind == Kind::Function)
            .max_by_key(|n| self.graph.adjacent(n.id).count())
            .or_else(|| self.graph.nodes.iter().find(|n| n.kind != Kind::File))
            .map_or(0, |n| n.id);
        self.anchor = None;
        self.source = None;
        self.page = 0;
        self.search_page = 0;
        self.reviewed.clear();
        self.mode = Mode::Neighbors;
    }
    fn neighbors(&self, id: usize) -> Vec<usize> {
        let mut edges = self
            .graph
            .adjacent(id)
            .filter(|&i| !self.confirmed_only || !self.graph.edges[i].inferred)
            .collect::<Vec<_>>();
        edges.sort_by_key(|&i| {
            let edge = &self.graph.edges[i];
            (edge.relation == Relation::Defines, edge.inferred, edge.line)
        });
        edges
    }
    fn path(&self) -> Option<Vec<usize>> {
        self.graph
            .shortest_path(self.anchor?, self.selected, self.confirmed_only)
    }
}
fn omitted(skip: &[String], path: &str) -> bool {
    skip.iter().any(|p| {
        path == p
            || path
                .strip_prefix(p)
                .is_some_and(|tail| tail.starts_with('/'))
    })
}
fn discard(v: &mut View) {
    v.workbench.codegraph.reviewed.clear();
    v.workbench.evidence.retain(|x| x.kind != "code");
}
fn mode(v: &mut View, m: Mode) {
    let s = &mut v.workbench.codegraph;
    s.mode = m;
    s.page = 0;
    s.source = None;
}
fn select(v: &mut View, id: usize) {
    let s = &mut v.workbench.codegraph;
    if id >= s.graph.nodes.len() {
        return;
    }
    s.selected = id;
    s.page = 0;
    s.source = None;
    s.mode = if s.anchor.is_some() {
        Mode::Path
    } else {
        Mode::Neighbors
    };
    v.workbench.scroll = 0.;
    v.workbench.set("cg-search", "");
    v.workbench.codegraph.search_page = 0;
}
fn begin(v: &mut View, op: &str) {
    let data = json!({
        "repo":v.workbench.value("cg-repo").trim(),
        "branch":v.workbench.value("cg-branch").trim(),
        "revision":v.workbench.value("cg-revision").trim(),
    });
    if v.workbench.request("codegraph", op, data) {
        v.workbench.status.clear()
    }
}
fn apply_scope(v: &mut View) {
    discard(v);
    let skip = v
        .workbench
        .value("cg-omit")
        .split([',', '，', '\n'])
        .map(|s| s.trim().trim_matches('/'))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let state = &mut v.workbench.codegraph;
    state.omitted = skip;
    state.refresh(state.revision);
    v.workbench.set("cg-search", "");
    v.workbench.set("cg-artifact", "");
}

pub fn finish(v: &mut View, op: &str, result: Result<Value, String>, _cx: &mut Ctx) {
    let value = match result {
        Ok(Value::Null) => return,
        Err(reason) => {
            v.workbench.status = reason;
            return;
        }
        Ok(value) => value,
    };
    let locale = v.admin_extras.locale;
    if op == "lcov-open" {
        let s = &mut v.workbench.codegraph;
        let result = s
            .coverage_request
            .take()
            .filter(|binding| binding == s.graph.binding())
            .and_then(|_| value.as_str())
            .and_then(|text| s.graph.import_lcov(text, true).ok());
        v.workbench.status = match result {
            Some(count) => format!(
                "{} · {count}",
                locale.text("已关联函数", "Functions matched")
            ),
            None => locale
                .text(
                    "LCOV 与当前源码不匹配。请检查版本、相对路径和行号。",
                    "LCOV mismatch. Check revision, relative paths and line numbers.",
                )
                .into(),
        };
        return;
    }
    if op == "events-save" {
        v.workbench.status = locale
            .text("已导出本机事件", "Local events exported")
            .into();
        return;
    }
    if op == "events-open" {
        let graph = &mut v.workbench.codegraph.graph;
        if let Some(count) = value.as_str().and_then(|s| graph.import_events(s)) {
            if count > 0 {
                let last = graph.nodes.len() - 1;
                v.workbench.codegraph.confirmed_only = false;
                v.workbench.codegraph.anchor = None;
                select(v, last);
            }
            v.workbench.status = format!(
                "{} · {count}",
                locale.text("新增本机事件", "Local events added")
            );
        } else {
            v.workbench.status=locale.text("文件无效，或仓库、版本、可见范围或现有标注不一致。未导入。","Invalid or mismatched repository, version, scope or local annotations. Nothing imported.").into();
        }
        return;
    }
    match serde_json::from_value::<Batch>(value)
        .map_err(|_| "Invalid source selection".to_string())
        .and_then(|batch| v.workbench.codegraph.history.index(batch))
    {
        Ok(()) => {
            v.workbench.codegraph.revision = 0;
            apply_scope(v);
            v.workbench.status.clear();
            v.workbench.scroll = 0.;
        }
        Err(e) => v.workbench.status = e,
    }
}

fn truncate(value: &str, max: usize) -> String {
    let mut chars = value.chars();
    let mut out: String = chars
        .by_ref()
        .take(max.max(3))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        out.push('…')
    }
    out
}
fn row() -> Div {
    h_flex().w_full().items_center().gap(7.).flex_wrap()
}
fn column() -> Div {
    v_flex().w_full().min_w(0.).gap(10.)
}

struct Ui<'a> {
    v: &'a View,
    theme: OpenLarkTheme,
    e: Entity<View>,
    width: f32,
    win: &'a Window,
    s: &'a State,
    graph: &'a Graph,
}
impl Ui<'_> {
    fn tr(&self, zh: &'static str, en: &'static str) -> &'static str {
        self.v.admin_extras.locale.text(zh, en)
    }
    fn button(
        &self,
        id: &str,
        title: &str,
        selected: bool,
        f: impl Fn(&mut View, &mut Ctx) + 'static,
    ) -> Div {
        controls::button(id, title, selected, self.theme, self.e.clone(), f)
    }
    fn link(
        &self,
        id: &str,
        label: &str,
        primary: bool,
        action: impl Fn(&mut View, &mut Ctx) + 'static,
    ) -> Div {
        controls::link(id, label, primary, self.theme, self.e.clone(), action)
    }
    fn input(&self, id: &str, placeholder: &str) -> Div {
        controls::input(
            id,
            placeholder,
            self.theme,
            self.e.clone(),
            self.win,
            self.v,
        )
    }
    fn caption(&self, content: &str) -> Div {
        crate::text_wrap::wrapped_text(
            content,
            ((self.width - 48.) / if content.is_ascii() { 7.6 } else { 12.5 }).max(12.) as usize,
            12.5,
            self.theme.kit.text_secondary,
            400,
        )
    }
    fn header(&self, content: &str) -> Div {
        crate::text_wrap::wrapped_text(
            content,
            ((self.width - 48.) / 9.).max(17.) as usize,
            15.,
            self.theme.kit.text_primary,
            640,
        )
    }
    fn panel(&self) -> Div {
        column()
            .p(15.)
            .rounded(12.)
            .border_1()
            .border_color(self.theme.kit.border)
            .bg(self.theme.surface_card)
    }
    fn pick(&self, id: usize, action: &str) -> Div {
        let n = &self.graph.nodes[id];
        let title = truncate(&n.label, ((self.width - 96.) / 15.).clamp(9., 32.) as usize);
        self.link(action, &title, id == self.s.selected, move |v, _| {
            select(v, id)
        })
    }
    fn source(&self, id: &str, path: &str, line: usize) -> Div {
        let loc = path.to_owned();
        let label = truncate(path.rsplit('/').next().unwrap_or(path), 16);
        self.link(id, &format!("{label}:{line}"), true, move |v, _| {
            v.workbench.codegraph.source = Some((loc.clone(), line));
        })
    }
    fn badge(&self, label: &str, ink: Color, bg: Color) -> Div {
        h_flex()
            .h(24.)
            .rounded(6.)
            .bg(bg)
            .px(8.)
            .items_center()
            .child(text(truncate(label, 26)).size(12.).weight(550).color(ink))
    }

    fn picker(&self) -> Div {
        let has_index = self.s.history.get(0).is_some();
        let mut bar = self.panel().id("cg-picker").p(19.).gap(13.);
        let title = self.tr("本机代码索引", "Local code index");
        let mut top = row()
            .child(crate::icons::code(18., self.theme.kit.accent))
            .child(
                text(title)
                    .size(16.)
                    .weight(650)
                    .color(self.theme.kit.text_primary),
            );
        if has_index {
            top = top.child(self.button(
                "cg-forget",
                self.tr("清除索引", "Clear index"),
                false,
                |v, _| {
                    discard(v);
                    v.workbench.codegraph = State::default();
                    for key in [
                        "cg-repo",
                        "cg-branch",
                        "cg-revision",
                        "cg-search",
                        "cg-artifact",
                        "cg-omit",
                        "cg-prompt",
                    ] {
                        v.workbench.set(key, "");
                    }
                },
            ));
        }
        bar = bar.child(top);
        if !has_index && self.width >= 600. {
            bar = bar.child(diagram::guide(self));
        }
        bar=bar.child(self.caption(self.tr(
            "只读本机目录，源码与最近 6 个版本留在当前窗口。每次最多 1,024 个文件、8 MiB。选择小型源码目录效果更好。",
            "Read only. Source and up to six revisions stay in this window. Select up to 1,024 files or 8 MiB."
        )));
        #[cfg(target_arch = "wasm32")]
        {
            bar = bar
                .child(self.input(
                    "cg-repo",
                    self.tr(
                        "项目标识（可选，用于区分同名文件夹）",
                        "Repository label (optional)",
                    ),
                ))
                .child(self.input(
                    "cg-branch",
                    self.tr("分支标签（可选）", "Branch label (optional)"),
                ))
                .child(self.input(
                    "cg-revision",
                    self.tr(
                        "版本标签（可选，浏览器不验证 Git）",
                        "Revision label (optional, unverified)",
                    ),
                ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            bar = bar.child(self.input(
                "cg-revision",
                self.tr("提交 SHA，留空读取 HEAD", "Commit SHA, defaults to HEAD"),
            ));
        }
        let mut buttons = row();
        #[cfg(not(target_arch = "wasm32"))]
        {
            buttons = buttons.child(self.button(
                "cg-git",
                self.tr("选择 Git 仓库", "Select Git repository"),
                true,
                |v, _| begin(v, "git"),
            ));
        }
        buttons = buttons.child(self.button(
            "cg-folder",
            self.tr("选择源码目录", "Open source folder"),
            cfg!(target_arch = "wasm32"),
            |v, _| begin(v, "folder"),
        ));
        bar = bar.child(self.input(
            "cg-omit",
            self.tr(
                "排除目录或文件，多个路径用逗号分隔",
                "Exclude paths, separated by commas",
            ),
        ));
        bar = bar
            .child(div().h(1.).w_full().bg(self.theme.kit.border))
            .child(buttons);
        if has_index {
            bar = bar.child(row().child(self.button(
                "cg-apply",
                self.tr("重新筛选", "Apply filters"),
                false,
                |v, _| apply_scope(v),
            )));
        }
        bar
    }

    fn explorer(&self) -> Div {
        let s = self.s;
        let Some(snapshot) = s.history.get(s.revision) else {
            return self.picker();
        };
        let graph = self.graph;
        let mut bar = row()
            .child(self.badge(
                &format!(
                    "{} · {}",
                    truncate(&snapshot.revision.branch, 12),
                    truncate(&snapshot.revision.commit, 9)
                ),
                self.theme.kit.accent,
                self.theme.active_bg,
            ))
            .child(self.badge(
                if snapshot.revision.working {
                    self.tr("工作副本", "Working copy")
                } else {
                    self.tr("已提交", "Committed")
                },
                self.theme.memory_accent,
                self.theme.memory_soft,
            ));
        bar = bar.child(
            text(format!(
                "{} {}  ·  {} {}",
                graph.nodes.len(),
                self.tr("节点", "nodes"),
                graph.edges.len(),
                self.tr("条关系", "edges")
            ))
            .size(13.)
            .color(self.theme.kit.text_secondary),
        );
        let mut out = column().gap(13.);
        if graph.nodes.is_empty() {
            return out
                .child(self.caption(self.tr(
                    "当前范围没有可见源码。",
                    "No visible sources in this scope.",
                )))
                .child(self.picker());
        }
        let query = self.v.workbench.value("cg-search").trim().to_lowercase();
        let mut search = column().child(self.input(
            "cg-search",
            self.tr(
                "查找符号、路由、表或文件路径…",
                "Find a symbol, route, table or path…",
            ),
        ));
        if !query.is_empty() {
            let matches = graph
                .nodes
                .iter()
                .filter(|n| {
                    n.label.to_lowercase().contains(&query)
                        || n.path.to_lowercase().contains(&query)
                })
                .collect::<Vec<_>>();
            let page = s.search_page.min(matches.len().saturating_sub(1) / 6);
            for n in matches.iter().skip(page * 6).take(6) {
                search = search.child(
                    row()
                        .child(self.pick(n.id, &format!("cg-find-{}", n.id)))
                        .child(
                            text(truncate(&format!("{}:{}", n.path, n.line), 30))
                                .size(12.)
                                .color(self.theme.kit.text_secondary),
                        ),
                );
            }
            search = search.child(self.pager(matches.len(), page, 6, true));
        }
        let mut tabs = row().gap(13.);
        for (i, (m, name)) in [
            (Mode::Neighbors, self.tr("局部图", "Neighbors")),
            (Mode::Path, self.tr("最短路径", "Shortest path")),
            (Mode::Impact, self.tr("影响分析", "Impact")),
            (Mode::Diff, self.tr("版本对比", "Revisions")),
            (Mode::Boundary, self.tr("系统边界", "Boundaries")),
        ]
        .into_iter()
        .enumerate()
        {
            tabs = tabs.child(controls::tab(
                &format!("cg-mode-{i}"),
                name,
                m == s.mode,
                self.theme,
                self.e.clone(),
                move |v, _| mode(v, m),
            ));
        }
        out = out
            .child(
                column()
                    .gap(0.)
                    .child(tabs)
                    .child(div().w_full().h(1.).bg(self.theme.kit.border)),
            )
            .child(bar)
            .child(search);
        let node = &graph.nodes[s.selected];
        let mut focus = self
            .panel()
            .gap(6.)
            .id("cg-focus")
            .child(
                row()
                    .child(self.badge(
                        self.kind(node.kind),
                        self.theme.memory_accent,
                        self.theme.memory_soft,
                    ))
                    .child(
                        text(truncate(
                            &node.label,
                            ((self.width - 90.) / 15.).max(10.) as usize,
                        ))
                        .size(16.)
                        .weight(650)
                        .color(self.theme.kit.text_primary),
                    ),
            )
            .child(self.caption(&format!(
                "{}  ·  {}:{}",
                node.boundary, node.path, node.line
            )));
        let start = node.id;
        focus = focus.child(
            row()
                .child(self.button(
                    "cg-start",
                    self.tr("设为起点", "Set start"),
                    s.anchor == Some(start),
                    move |v, _| {
                        v.workbench.codegraph.anchor = Some(start);
                        mode(v, Mode::Path);
                    },
                ))
                .child(self.source("cg-view", &node.path, node.line))
                .child(self.button(
                    "cg-strict",
                    if s.confirmed_only {
                        self.tr("仅确定关系 ✓", "Confirmed only ✓")
                    } else {
                        self.tr("包含推断", "Include inferred")
                    },
                    s.confirmed_only,
                    |v, _| {
                        v.workbench.codegraph.confirmed_only =
                            !v.workbench.codegraph.confirmed_only;
                        v.workbench.codegraph.page = 0;
                    },
                )),
        );
        if let Some((path, line)) = &s.source {
            let mut snippet = column()
                .p(10.)
                .rounded(8.)
                .bg(self.theme.surface_subtle)
                .child(self.caption(path));
            for i in line.saturating_sub(2).max(1)..=line + 2 {
                if let Some(body) = snapshot.line(path, i) {
                    let label = format!(
                        "{i:>4}  {}",
                        truncate(body.trim(), ((self.width - 105.) / 11.).max(10.) as usize)
                    );
                    snippet = snippet.child(text(label).size(12.).color(if i == *line {
                        self.theme.kit.accent
                    } else {
                        self.theme.kit.text_secondary
                    }));
                }
            }
            focus = focus.child(snippet);
        }
        out = out.child(focus);
        let panel = match s.mode {
            Mode::Neighbors => self.neighborhood(),
            Mode::Impact => self.impact(),
            Mode::Path => self.path(),
            Mode::Diff => self.diff(),
            Mode::Boundary => self.boundary(),
        };
        out.child(panel).child(self.picker())
    }
}

pub fn render(
    v: &View,
    t: OpenLarkTheme,
    e: Entity<View>,
    w: f32,
    win: &Window,
    _cx: &mut Ctx,
) -> Div {
    let s = &v.workbench.codegraph;
    let ui = Ui {
        v,
        theme: t,
        e,
        width: w,
        win,
        s,
        graph: &s.graph,
    };
    column().id("codegraph-workspace").child(ui.explorer())
}
