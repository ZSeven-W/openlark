//! Side panel: search results, the selected node with its relations, or an overview.

use std::collections::BTreeMap;

use openlark_core::graph_layout::is_hub;

use super::*;

const ROWS_PER_RELATION: usize = 40;
const MAX_RESULTS: usize = 60;

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    view: &OpenLarkAppView,
    scene: &Rc<GraphScene>,
    matches: Option<&[usize]>,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let st = &view.knowledge_graph;
    let ctx = Ctx {
        scene,
        locale,
        theme,
        entity: entity.clone(),
    };
    let selected = st.selected.as_deref().and_then(|id| scene.find(id));
    let content = match (selected, matches) {
        (Some(node), _) => ctx.details(node),
        (None, Some(hits)) => ctx.results(hits),
        (None, None) => ctx.overview(),
    };
    div()
        .id("kg-panel")
        .size_full()
        .bg(theme.surface_subtle)
        .child(
            VScroll::new("kg-panel-scroll", st.panel_scroll, content.w_full().p(14.0))
                .theme(theme.kit)
                .bg(theme.surface_subtle)
                .on_scroll(move |dy, max, _, app| {
                    entity.update(app, |v, cx| {
                        let y = &mut v.knowledge_graph.panel_scroll;
                        *y = (*y - dy).clamp(0.0, max);
                        cx.notify();
                    })
                }),
        )
}

struct Ctx<'a> {
    scene: &'a Rc<GraphScene>,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
}

impl Ctx<'_> {
    fn heading(&self, label: &str, count: Option<usize>) -> Div {
        h_flex()
            .w_full()
            .pt(4.0)
            .gap(6.0)
            .items_center()
            .child(
                text(label)
                    .size(11.5)
                    .weight(600)
                    .color(self.theme.kit.text_secondary),
            )
            .when_some(count, |d, n| {
                d.child(
                    text(n.to_string())
                        .size(11.5)
                        .color(self.theme.kit.text_muted),
                )
            })
    }

    /// One clickable node; `key` keeps the element ids of different lists apart.
    fn row(&self, key: &'static str, node: usize, value: Option<String>) -> Div {
        let n = &self.scene.graph.nodes[node];
        let (e, scene, theme) = (self.entity.clone(), self.scene.clone(), self.theme);
        h_flex()
            .id((key, node))
            .w_full()
            .min_w(0.0)
            .h(28.0)
            .px(6.0)
            .gap(8.0)
            .items_center()
            .rounded(6.0)
            .cursor_pointer()
            .hover(|s| s.bg(theme.hover_bg))
            .on_click(move |_, _, app| {
                e.update(app, |v, cx| {
                    v.knowledge_graph.focus(&scene, node);
                    cx.notify();
                })
            })
            .child(swatch(n.kind, theme, true))
            .child(
                div().flex_1().min_w(0.0).child(
                    text(n.label.clone())
                        .size(12.5)
                        .color(theme.kit.text_primary)
                        .truncate(),
                ),
            )
            .when_some(value, |d, v| {
                d.child(text(v).size(11.5).color(theme.kit.text_muted))
            })
    }

    fn more(&self, hidden: usize) -> Div {
        div().px(6.0).when(hidden > 0, |d| {
            d.child(
                text(format!("+{hidden} {}", t(self.locale, "kg.more")))
                    .size(11.5)
                    .color(self.theme.kit.text_muted),
            )
        })
    }

    fn overview(&self) -> Div {
        let g = &self.scene.graph;
        let hubs = self
            .scene
            .by_degree
            .iter()
            .copied()
            .filter(|&i| is_hub(g.nodes[i].kind) && !self.scene.touching[i].is_empty())
            .take(14);
        let mut list = v_flex().w_full().gap(1.0);
        for i in hubs {
            let degree = self.scene.touching[i].len().to_string();
            list = list.child(self.row("kg-hub", i, Some(degree)));
        }
        v_flex()
            .gap(8.0)
            .child(
                text(g.name.clone())
                    .size(14.0)
                    .weight(600)
                    .color(self.theme.kit.text_primary)
                    .truncate(),
            )
            .child(
                text(format!(
                    "{} {} · {} {}",
                    g.nodes.len(),
                    t(self.locale, "kg.nodes"),
                    g.edges.len(),
                    t(self.locale, "kg.edges")
                ))
                .size(12.0)
                .color(self.theme.kit.text_muted),
            )
            .child(self.heading(t(self.locale, "kg.hubs"), None))
            .child(list)
    }

    fn results(&self, hits: &[usize]) -> Div {
        let mut list = v_flex().w_full().gap(1.0);
        for &i in hits.iter().take(MAX_RESULTS) {
            list = list.child(self.row("kg-hit", i, None));
        }
        v_flex()
            .gap(8.0)
            .child(self.heading(t(self.locale, "kg.results"), Some(hits.len())))
            .when(hits.is_empty(), |d| {
                d.child(
                    text(t(self.locale, "kg.no_results"))
                        .size(12.5)
                        .color(self.theme.kit.text_muted),
                )
            })
            .child(list)
            .child(self.more(hits.len().saturating_sub(MAX_RESULTS)))
    }

    fn details(&self, node: usize) -> Div {
        let (theme, locale) = (self.theme, self.locale);
        let n = &self.scene.graph.nodes[node];
        let close = self.entity.clone();
        let mut out = v_flex().gap(8.0).child(
            h_flex()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(swatch(n.kind, theme, true))
                .child(
                    div().flex_1().min_w(0.0).child(
                        text(kind_label(locale, n.kind))
                            .size(12.0)
                            .color(theme.kit.text_secondary),
                    ),
                )
                .child(
                    icons::icon_button(
                        "kg-clear",
                        icons::close(12.0, theme.kit.text_muted),
                        24.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            close.update(app, |v, cx| {
                                v.knowledge_graph.select(None);
                                cx.notify();
                            })
                        },
                    )
                    .a11y_label(t(locale, "kg.clear")),
                ),
        );
        let wrap = |s: &str, size: f32, color: Color, weight: u16| {
            crate::text_wrap::wrapped_text(s, (262.0 / size / 0.56) as usize, size, color, weight)
        };
        out = out.child(div().id("kg-selected").child(wrap(
            &n.label,
            15.0,
            theme.kit.text_primary,
            600,
        )));
        if let Some(doc) = n.metadata.get("doc") {
            out = out.child(wrap(doc, 12.0, theme.kit.text_secondary, 400));
        }

        let doc_id = n
            .path
            .as_deref()
            .and_then(|p| p.strip_prefix("doc:"))
            .and_then(|p| p.parse::<u64>().ok());
        if let Some(id) = doc_id {
            let e = self.entity.clone();
            out = out.child(
                Button::new("kg-open-doc", t(locale, "kg.open_doc"))
                    .secondary()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e.update(app, |v, cx| {
                            v.open_doc(id, cx);
                            cx.notify();
                        });
                    }),
            );
        } else if let Some(path) = n.path.as_deref().filter(|p| !p.is_empty()) {
            let at = match n.metadata.get("line") {
                Some(line) => format!("{path}:{line}"),
                None => path.to_string(),
            };
            out = out
                .child(self.heading(t(locale, "kg.location"), None))
                .child(wrap(&at, 12.0, theme.kit.text_primary, 400));
        }
        let mut facts = h_flex().w_full().flex_wrap().gap(14.0);
        let mut any = false;
        for key in [
            "language", "files", "lines", "symbols", "methods", "symKind",
        ] {
            let label = t_dyn(locale, &format!("kg.meta.{key}")).unwrap_or(key);
            if let Some(v) = n.metadata.get(key).filter(|v| !v.is_empty()) {
                any = true;
                facts = facts.child(
                    v_flex()
                        .gap(1.0)
                        .child(text(label).size(11.0).color(theme.kit.text_muted))
                        .child(
                            text(v.clone())
                                .size(12.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        ),
                );
            }
        }
        out.when(any, |d| d.child(facts))
            .children(self.relations(node))
    }

    /// Neighbors grouped by relation and direction, most used first.
    fn relations(&self, node: usize) -> Vec<Div> {
        /// Incoming, relation order, and relation name.
        type Group<'a> = (bool, usize, &'a str);
        let mut groups: BTreeMap<Group, Vec<(usize, usize)>> = BTreeMap::new();
        for &i in &self.scene.touching[node] {
            let e = self.scene.edges[i];
            let incoming = e.to == node;
            groups
                .entry((incoming, e.relation as usize, e.relation.as_str()))
                .or_default()
                .push((self.scene.other_end(i, node), e.weight));
        }
        groups
            .into_iter()
            .map(|((incoming, _, relation), mut nodes)| {
                nodes.sort_by_key(|&(i, w)| {
                    (
                        std::cmp::Reverse(w),
                        self.scene.graph.nodes[i].label.clone(),
                    )
                });
                let (key, id) = if incoming {
                    (format!("kg.rel.{relation}.in"), "kg-rel-in")
                } else {
                    (format!("kg.rel.{relation}"), "kg-rel-out")
                };
                let label = t_dyn(self.locale, &key)
                    .or_else(|| t_dyn(self.locale, "kg.rel.owner.in"))
                    .unwrap_or("");
                let mut list = v_flex().w_full().gap(1.0);
                for &(i, w) in nodes.iter().take(ROWS_PER_RELATION) {
                    let files = (w > 0)
                        .then(|| format!("{w} {}", t(self.locale, "kg.meta.files").to_lowercase()));
                    list = list.child(self.row(id, i, files));
                }
                v_flex()
                    .w_full()
                    .gap(4.0)
                    .child(self.heading(label, Some(nodes.len())))
                    .child(list)
                    .child(self.more(nodes.len().saturating_sub(ROWS_PER_RELATION)))
            })
            .collect()
    }
}
