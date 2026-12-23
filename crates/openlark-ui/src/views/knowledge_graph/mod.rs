//! Interactive knowledge graph: the workspace's documents and memories, or an analyzed codebase.

mod canvas;
mod panel;
mod scene;

use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::llm_wiki::{CodeKnowledgeGraph, KgNodeKind, LlmWiki};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use super::op_canvas::{get_canvas_geometry, OpCanvasTransform};
use crate::app_view::OpenLarkAppView;
use crate::i18n::{t, t_dyn, Locale};
use crate::icons::{self, IconLayer, SvgIcon};
use crate::line_text::line_text;
use crate::theme::OpenLarkTheme;

pub use scene::GraphScene;

const CANVAS_KEY: &str = "knowledge-graph";
const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 4.0;

#[derive(Debug, Clone, Copy)]
struct Drag {
    last: Point2D,
    moved: bool,
}

#[derive(Debug, Default)]
pub struct KnowledgeGraphState {
    code: Option<Rc<GraphScene>>,
    show_code: bool,
    hidden: HashSet<KgNodeKind>,
    selected: Option<String>,
    hovered: Option<usize>,
    /// `None` keeps the whole graph in view.
    manual: Option<OpCanvasTransform>,
    drag: Option<Drag>,
    panel_scroll: f32,
    /// The workspace graph for the snapshot with this fingerprint.
    workspace: RefCell<Option<(u64, Rc<GraphScene>)>>,
}

impl KnowledgeGraphState {
    /// Shows an analyzed codebase, e.g. the `knowledge-graph.json` of `openlark wiki reverse`.
    pub fn load_code_graph(&mut self, graph: CodeKnowledgeGraph) {
        self.code = Some(Rc::new(GraphScene::new(graph)));
        self.set_source(true);
    }

    fn set_source(&mut self, code: bool) {
        self.show_code = code;
        self.selected = None;
        self.hovered = None;
        self.manual = None;
        self.hidden.clear();
        self.panel_scroll = 0.0;
    }

    pub fn selected_id(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn is_hidden(&self, kind: KgNodeKind) -> bool {
        self.hidden.contains(&kind)
    }

    pub fn is_fitted(&self) -> bool {
        self.manual.is_none()
    }

    pub fn select(&mut self, id: Option<String>) {
        self.selected = id;
        self.panel_scroll = 0.0;
    }

    fn toggle_kind(&mut self, kind: KgNodeKind) {
        if !self.hidden.remove(&kind) {
            self.hidden.insert(kind);
        }
        self.hovered = None;
    }

    fn current(&self) -> Option<(Rect, OpCanvasTransform)> {
        get_canvas_geometry(CANVAS_KEY)
    }

    /// Zooms around `anchor` (window coordinates), or the middle of the canvas.
    fn zoom_by(&mut self, factor: f32, anchor: Option<Point2D>) {
        let Some((bounds, shown)) = self.current() else {
            return;
        };
        let from = self.manual.unwrap_or(shown);
        let zoom = (from.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let ratio = zoom / from.zoom;
        let at = anchor.map_or(
            Point2D::new(bounds.size.x / 2.0, bounds.size.y / 2.0),
            |p| p - bounds.origin,
        );
        self.manual = Some(OpCanvasTransform {
            zoom,
            pan: at + (from.pan - at) * ratio,
        });
    }

    fn pan_by(&mut self, delta: Point2D) {
        if let Some(mut view) = self.manual.or_else(|| self.current().map(|c| c.1)) {
            view.pan += delta;
            self.manual = Some(view);
        }
    }

    /// Selects a node and brings it to the middle, close enough to read its surroundings.
    fn focus(&mut self, scene: &GraphScene, node: usize) {
        self.select(Some(scene.graph.nodes[node].id.clone()));
        self.hidden.remove(&scene.graph.nodes[node].kind);
        if let Some((bounds, shown)) = self.current() {
            let zoom = self.manual.unwrap_or(shown).zoom.max(1.3);
            let p = scene.layout.nodes[node];
            self.manual = Some(OpCanvasTransform {
                zoom,
                pan: Point2D::new(
                    bounds.size.x / 2.0 - p.x * zoom,
                    bounds.size.y / 2.0 - p.y * zoom,
                ),
            });
        }
    }

    fn hit(&self, scene: &GraphScene, at: Point2D) -> Option<usize> {
        let (bounds, view) = self.current()?;
        let p = view.screen_to_doc(bounds.origin, at);
        let slack = 5.0 / view.zoom;
        (0..scene.layout.nodes.len())
            .filter(|&i| !self.hidden.contains(&scene.graph.nodes[i].kind))
            .filter_map(|i| {
                let n = scene.layout.nodes[i];
                let d = (p.x - n.x).hypot(p.y - n.y) - n.radius;
                (d <= slack).then_some((d, i))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|h| h.1)
    }

    fn pointer_down(&mut self, at: Point2D) {
        self.drag = Some(Drag {
            last: at,
            moved: false,
        });
    }

    fn pointer_move(&mut self, scene: &GraphScene, at: Point2D) -> bool {
        let Some(drag) = self.drag else {
            let hovered = self.hit(scene, at);
            let changed = hovered != self.hovered;
            self.hovered = hovered;
            return changed;
        };
        let delta = at - drag.last;
        // A click with a trembling hand is still a click.
        if !drag.moved && delta.x.hypot(delta.y) < 3.0 {
            return false;
        }
        self.drag = Some(Drag {
            last: at,
            moved: true,
        });
        self.pan_by(delta);
        true
    }

    fn pointer_up(&mut self, scene: &GraphScene, at: Point2D) {
        if self.drag.take().is_some_and(|d| !d.moved) {
            let id = self.hit(scene, at).map(|i| scene.graph.nodes[i].id.clone());
            self.select(id);
        }
    }
}

impl OpenLarkAppView {
    pub(crate) fn graph_scene(&self) -> Rc<GraphScene> {
        let st = &self.knowledge_graph;
        if let Some(code) = st.code.as_ref().filter(|_| st.show_code) {
            return code.clone();
        }
        let mut h = DefaultHasher::new();
        for d in &self.snapshot.docs {
            (d.id, &d.title, &d.kind, d.trashed).hash(&mut h);
        }
        for c in &self.snapshot.doc_contents {
            (c.doc_id, &c.markdown).hash(&mut h);
        }
        for m in self.snapshot.noema.active_memories() {
            (&m.entities, m.source_doc_id).hash(&mut h);
        }
        let key = h.finish();
        let mut cache = st.workspace.borrow_mut();
        if let Some((_, scene)) = cache.as_ref().filter(|(k, _)| *k == key) {
            return scene.clone();
        }
        let wiki = LlmWiki::from_workspace_snapshot(
            &self.snapshot.docs,
            &self.snapshot.doc_contents,
            &self.snapshot.noema,
        );
        let scene = Rc::new(GraphScene::new(wiki.knowledge_graph));
        *cache = Some((key, scene.clone()));
        scene
    }
}

pub(super) fn kind_color(kind: KgNodeKind, dark: bool) -> Color {
    let (r, g, b) = match (kind, dark) {
        (KgNodeKind::Module, false) => (0x25, 0x7D, 0xE0),
        (KgNodeKind::Module, true) => (0x33, 0x8C, 0xED),
        (KgNodeKind::Route, false) => (0xF4, 0x72, 0x30),
        (KgNodeKind::Route, true) => (0xE7, 0x66, 0x24),
        (KgNodeKind::WikiPage, false) => (0x00, 0xB8, 0x94),
        (KgNodeKind::WikiPage, true) => (0x00, 0xA8, 0x88),
        (KgNodeKind::Table, false) => (0xF2, 0xA6, 0x00),
        (KgNodeKind::Table, true) => (0xD2, 0x8E, 0x05),
        (KgNodeKind::McpTool, false) => (0xEE, 0x7F, 0xAC),
        (KgNodeKind::McpTool, true) => (0xE2, 0x4D, 0x8B),
        (KgNodeKind::EnvVar, false) => (0x00, 0x8A, 0x17),
        (KgNodeKind::EnvVar, true) => (0x0A, 0xAC, 0x23),
        (KgNodeKind::Concept, false) => (0x6A, 0x4C, 0xE2),
        (KgNodeKind::Concept, true) => (0x98, 0x87, 0xEF),
        (KgNodeKind::CliCommand, false) => (0xEC, 0x46, 0x47),
        (KgNodeKind::CliCommand, true) => (0xEB, 0x62, 0x63),
        (KgNodeKind::Symbol, _) => (0x8A, 0x91, 0x9C),
        (KgNodeKind::File, _) => (0x6C, 0x74, 0x80),
    };
    Color::rgb_u8(r, g, b)
}

pub(super) fn is_dark(theme: OpenLarkTheme) -> bool {
    theme.canvas_bg.r + theme.canvas_bg.g + theme.canvas_bg.b < 1.5
}

/// The same shape a kind has on the canvas.
fn swatch(kind: KgNodeKind, theme: OpenLarkTheme, on: bool) -> Div {
    let color = if on {
        kind_color(kind, is_dark(theme))
    } else {
        theme.kit.border_strong
    };
    // Every shape gets the same box, so the labels after it line up.
    let slot = h_flex()
        .w(11.0)
        .h(11.0)
        .flex_shrink_0()
        .items_center()
        .justify_center();
    if kind == KgNodeKind::Concept {
        return slot.child(SvgIcon::new(
            11.0,
            vec![IconLayer::Fill {
                d: "M12 0L24 12L12 24L0 12Z",
                color,
                viewbox: 24.0,
                even_odd: false,
            }],
        ));
    }
    let round = !canvas::is_square(kind);
    slot.child(
        div()
            .w(9.0)
            .h(9.0)
            .rounded(if round { 4.5 } else { 2.0 })
            .bg(color),
    )
}

pub(super) fn kind_label(locale: Locale, kind: KgNodeKind) -> &'static str {
    t_dyn(locale, &format!("kg.kind.{}", kind.as_str())).unwrap_or(kind.cluster_title())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let st = &view.knowledge_graph;
    let scene = view.graph_scene();
    let compact = profile.mode == LayoutMode::Compact;
    let query = cx
        .read_entity(&view.kg_search_input)
        .value()
        .trim()
        .to_lowercase();
    let matches = (!query.is_empty()).then(|| scene.search(&query));

    let toolbar = h_flex()
        .w_full()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(
            div()
                .w(if compact { 220.0 } else { 280.0 })
                .child(Input::new("kg-search", view.kg_search_input.clone()).theme(theme.kit)),
        )
        .when(st.code.is_some(), |d| {
            d.child(source_switch(view, locale, theme, entity.clone()))
        })
        .child(legend(view, &scene, locale, theme, entity.clone()));

    if scene.graph.nodes.is_empty() {
        return v_flex().size_full().gap(12.0).child(toolbar).child(
            v_flex()
                .id("kg-empty")
                .w_full()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(8.0)
                .child(icons::network(32.0, theme.kit.text_muted))
                .child(
                    text(t(locale, "kg.empty"))
                        .size(15.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text(t(locale, "kg.empty_hint"))
                        .size(12.5)
                        .color(theme.kit.text_muted),
                ),
        );
    }

    let board = canvas::render(view, &scene, matches.as_deref(), theme, entity.clone())
        .child(zoom_controls(locale, theme, entity.clone()));
    let details = panel::render(view, &scene, matches.as_deref(), locale, theme, entity);
    // A phone has no room for an overview nobody asked for.
    let brief = compact && st.selected.is_none() && matches.is_none();
    let body = if brief {
        v_flex().child(board)
    } else if compact {
        v_flex()
            .child(div().w_full().flex_1().min_h(0.0).child(board))
            .child(div().w_full().h(240.0).flex_shrink_0().child(details))
    } else {
        h_flex()
            .items_stretch()
            .child(div().flex_1().h_full().min_w(0.0).child(board))
            .child(div().w(1.0).h_full().bg(theme.border_subtle))
            .child(div().w(296.0).h_full().flex_shrink_0().child(details))
    };
    v_flex().size_full().gap(12.0).child(toolbar).child(
        div().w_full().flex_1().min_h(0.0).child(
            body.size_full()
                .rounded(12.0)
                .overflow_hidden()
                .border_1()
                .border_color(theme.border_subtle),
        ),
    )
}

fn source_switch(
    view: &OpenLarkAppView,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let mut row = h_flex()
        .p(3.0)
        .gap(2.0)
        .rounded(8.0)
        .bg(theme.surface_subtle);
    for (code, id, label) in [
        (false, "kg-source-workspace", "kg.source.workspace"),
        (true, "kg-source-code", "kg.source.code"),
    ] {
        let active = view.knowledge_graph.show_code == code;
        let e = entity.clone();
        row = row.child(
            h_flex()
                .id(id)
                .h(26.0)
                .px(10.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .when(active, |d| d.bg(theme.surface_card))
                .on_click(move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.knowledge_graph.set_source(code);
                        cx.notify();
                    })
                })
                .child(
                    text(t(locale, label))
                        .size(12.5)
                        .weight(if active { 600 } else { 500 })
                        .color(if active {
                            theme.kit.text_primary
                        } else {
                            theme.kit.text_secondary
                        }),
                ),
        );
    }
    row
}

/// Every kind present, with its count. Clicking one hides or shows it on the map.
fn legend(
    view: &OpenLarkAppView,
    scene: &GraphScene,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let mut row = h_flex().flex_1().gap(4.0).items_center().flex_wrap();
    for kind in scene::KINDS {
        let count = scene.count(kind);
        if count == 0 {
            continue;
        }
        let on = !view.knowledge_graph.is_hidden(kind);
        let e = entity.clone();
        row = row.child(
            h_flex()
                .id(("kg-kind", kind.rank()))
                .h(28.0)
                .px(9.0)
                .gap(6.0)
                .items_center()
                .rounded(7.0)
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.knowledge_graph.toggle_kind(kind);
                        cx.notify();
                    })
                })
                .child(swatch(kind, theme, on))
                .child(
                    line_text(kind_label(locale, kind))
                        .size(12.0)
                        .weight(500)
                        .color(if on {
                            theme.kit.text_primary
                        } else {
                            theme.kit.text_muted
                        }),
                )
                .child(
                    line_text(count.to_string())
                        .size(12.0)
                        .color(theme.kit.text_muted),
                ),
        );
    }
    row
}

fn zoom_controls(locale: Locale, theme: OpenLarkTheme, entity: Entity<OpenLarkAppView>) -> Div {
    let button = |id: &'static str, d: &'static str, label: &'static str, factor: Option<f32>| {
        let e = entity.clone();
        let icon = SvgIcon::new(
            16.0,
            vec![IconLayer::Stroke {
                d,
                color: theme.kit.text_secondary,
                width: 1.75,
            }],
        );
        icons::icon_button(id, icon, 28.0, theme.hover_bg, move |_, _, app| {
            e.update(app, |v, cx| {
                match factor {
                    Some(f) => v.knowledge_graph.zoom_by(f, None),
                    None => v.knowledge_graph.manual = None,
                }
                cx.notify();
            })
        })
        .a11y_label(t(locale, label))
    };
    h_flex()
        .absolute()
        .left(12.0)
        .bottom(12.0)
        .p(3.0)
        .gap(2.0)
        .rounded(9.0)
        .bg(theme.surface_card)
        .border_1()
        .border_color(theme.border_subtle)
        .block_mouse()
        .child(button(
            "kg-fit",
            "M3 9V4H9M15 4H21V9M21 15V20H15M9 20H3V15",
            "kg.fit",
            None,
        ))
        .child(button(
            "kg-zoom-out",
            "M5 12H19",
            "kg.zoom_out",
            Some(1.0 / 1.3),
        ))
        .child(button(
            "kg-zoom-in",
            "M12 5V19M5 12H19",
            "kg.zoom_in",
            Some(1.3),
        ))
}
