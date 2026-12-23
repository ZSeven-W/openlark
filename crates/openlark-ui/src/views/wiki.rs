use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::llm_wiki::LlmWiki;
use openlark_core::noema::{
    fusion_recall, NoemaMemoryKind, NoemaMemoryRecord, NoemaMemoryStatus, NoemaPageIndex,
    NoemaReviewAction, NoemaScope, NoemaSensitivity, NoemaWritePolicy,
};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::{OpenLarkAppView, WikiTab};
use crate::i18n::{t, Locale};
use crate::icons;
use crate::text_wrap::wrapped_text;
use crate::theme::OpenLarkTheme;

pub fn render_wiki_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let compact = profile.mode == LayoutMode::Compact;
    let pad = if compact { 16.0 } else { 36.0 };
    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 110.0);

    let e_new_wiki = entity.clone();
    let e_ask_ai = entity.clone();
    let e_scroll = entity.clone();
    let wiki_name_focus = view.wiki_name_input.clone();

    let active_memories: Vec<&NoemaMemoryRecord> = view.snapshot.noema.active_memories();
    let pending_candidates = view.snapshot.noema.pending_candidates();
    let page_index = NoemaPageIndex::build(&view.snapshot.noema.memories);
    let total_docs = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .count();

    let header = v_flex()
        .w_full()
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .pl(pad + extra_pl)
                .pr(pad + extra_pr)
                .pt(view.titlebar_inset + 14.0)
                .pb(14.0)
                .justify_between()
                .items_center()
                .gap(10.0)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w(0.0)
                        .gap(10.0)
                        .items_center()
                        .when_some(
                            super::collapsed_sidebar_button(view, profile, theme, entity.clone()),
                            |d, btn| d.child(btn),
                        )
                        .child(
                            h_flex()
                                .w(38.0)
                                .h(38.0)
                                .flex_shrink_0()
                                .rounded(10.0)
                                .bg(theme.memory_soft)
                                .border_1()
                                .border_color(theme.memory_border)
                                .items_center()
                                .justify_center()
                                .child(icons::brain(19.0, theme.memory_accent)),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w(0.0)
                                .overflow_hidden()
                                .gap(2.0)
                                .child(
                                    h_flex()
                                        .gap(8.0)
                                        .items_center()
                                        .child(
                                            text(t(locale, "wiki.title"))
                                                .size(20.0)
                                                .weight(700)
                                                .color(theme.kit.text_primary),
                                        )
                                        .child(
                                            div()
                                                .px(8.0)
                                                .py(2.0)
                                                .rounded(999.0)
                                                .bg(theme.memory_soft)
                                                .border_1()
                                                .border_color(theme.memory_border)
                                                .child(
                                                    text(if view.snapshot.noema.native_engine_active {
                                                        "noema-core"
                                                    } else {
                                                        "Noema Engine"
                                                    })
                                                    .size(10.5)
                                                    .weight(600)
                                                    .color(theme.memory_accent),
                                                ),
                                        ),
                                )
                                .child(
                                    text(t(locale, "wiki.subtitle"))
                                        .size(12.0)
                                        .color(theme.kit.text_muted),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .gap(8.0)
                        .items_center()
                        .when(!compact, |d| {
                            d.child(
                                h_flex()
                                    .id("wiki-ask-ai-btn")
                                    .h(32.0)
                                    .px(12.0)
                                    .gap(5.0)
                                    .items_center()
                                    .rounded(8.0)
                                    .bg(theme.surface_card)
                                    .border_1()
                                    .border_color(theme.border_subtle)
                                    .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_ask_ai.update(app, |this, tcx| {
                                            this.workspace_ai_open = true;
                                            tcx.notify();
                                        });
                                    })
                                    .child(icons::sparkles(14.0, theme.kit.accent))
                                    .child(
                                        text(t(locale, "home.ask_ai"))
                                            .size(12.5)
                                            .weight(600)
                                            .color(theme.kit.text_primary),
                                    ),
                            )
                        })
                        .child(
                            Button::new("wiki-new-btn", t(locale, "wiki.new_space"))
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |win, app| {
                                    let fh = wiki_name_focus.read(app).focus_handle().clone();
                                    e_new_wiki.update(app, |this, tcx| {
                                        this.wiki_create_open = true;
                                        tcx.notify();
                                    });
                                    win.focus(&fh);
                                }),
                        ),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.border_subtle));

    // 4 interactive KPI cards
    let kpi_strip = h_flex()
        .w_full()
        .gap(12.0)
        .flex_wrap()
        .child(kpi_card(
            "wiki-kpi-spaces",
            icons::wiki(17.0, theme.kit.accent),
            theme.active_bg,
            "知识空间",
            format!("{}", view.snapshot.wiki_spaces.len()),
            format!("共 {total_docs} 篇协同文档"),
            view.wiki_tab == WikiTab::Spaces,
            compact,
            theme,
            entity.clone(),
            WikiTab::Spaces,
        ))
        .child(kpi_card(
            "wiki-kpi-cortex",
            icons::brain(17.0, theme.memory_accent),
            theme.memory_soft,
            "皮层记忆 (Cortex)",
            format!("{}", active_memories.len()),
            "已结构化 · 可解释召回".to_string(),
            view.wiki_tab == WikiTab::Cortex,
            compact,
            theme,
            entity.clone(),
            WikiTab::Cortex,
        ))
        .child(kpi_card(
            "wiki-kpi-hippocampus",
            icons::inbox(17.0, theme.status_rev_fg),
            theme.status_rev_bg,
            "海马体待审核",
            format!("{}", pending_candidates.len()),
            if pending_candidates.is_empty() {
                "队列已清空".to_string()
            } else {
                "待人工确认入库".to_string()
            },
            view.wiki_tab == WikiTab::Hippocampus,
            compact,
            theme,
            entity.clone(),
            WikiTab::Hippocampus,
        ))
        .child(kpi_card(
            "wiki-kpi-pageindex",
            icons::network(17.0, theme.status_done_fg),
            theme.status_done_bg,
            "主题图谱 (PageIndex)",
            format!("{}", page_index.pages.len()),
            "实体聚合 · 零向量索引".to_string(),
            view.wiki_tab == WikiTab::PageIndex,
            compact,
            theme,
            entity.clone(),
            WikiTab::PageIndex,
        ));

    // Segmented Sub-Tab Bar
    let tabs = [
        (WikiTab::Spaces, "wiki-tab-spaces", t(locale, "wiki.tab.spaces"), None),
        (
            WikiTab::Cortex,
            "wiki-tab-cortex",
            t(locale, "wiki.tab.cortex"),
            Some(active_memories.len()),
        ),
        (
            WikiTab::Hippocampus,
            "wiki-tab-hippocampus",
            t(locale, "wiki.tab.hippocampus"),
            (!pending_candidates.is_empty()).then_some(pending_candidates.len()),
        ),
        (
            WikiTab::PageIndex,
            "wiki-tab-pageindex",
            t(locale, "wiki.tab.pageindex"),
            Some(page_index.pages.len()),
        ),
        (WikiTab::Graph, "wiki-tab-graph", t(locale, "wiki.tab.graph"), None),
        (
            WikiTab::RecallAudit,
            "wiki-tab-recall",
            t(locale, "wiki.tab.recall"),
            None,
        ),
    ];

    let mut tab_bar = h_flex()
        .w_full()
        .p(4.0)
        .gap(4.0)
        .flex_wrap()
        .rounded(10.0)
        .bg(theme.surface_subtle)
        .border_1()
        .border_color(theme.border_subtle);

    for (tab, id, label, count) in tabs {
        let active = view.wiki_tab == tab;
        let e_tab = entity.clone();
        tab_bar = tab_bar.child(
            h_flex()
                .id(id)
                .h(32.0)
                .px(12.0)
                .gap(6.0)
                .items_center()
                .rounded(7.0)
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(theme.surface_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                })
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_tab.update(app, |this, tcx| {
                        this.wiki_tab = tab;
                        tcx.notify();
                    });
                })
                .child(
                    text(label)
                        .size(13.0)
                        .weight(if active { 600 } else { 500 })
                        .color(if active {
                            theme.kit.text_primary
                        } else {
                            theme.kit.text_secondary
                        }),
                )
                .when_some(count, |d, cnt| {
                    let is_hip = tab == WikiTab::Hippocampus;
                    d.child(icons::count_badge(
                        match tab {
                            WikiTab::Cortex => "wiki-cnt-cortex",
                            WikiTab::Hippocampus => "wiki-cnt-hip",
                            WikiTab::PageIndex => "wiki-cnt-page",
                            _ => "wiki-cnt-tab",
                        },
                        format!("{cnt}"),
                        if is_hip {
                            theme.memory_soft
                        } else {
                            theme.surface_subtle
                        },
                        if is_hip {
                            theme.memory_accent
                        } else {
                            theme.kit.text_secondary
                        },
                        Some(if is_hip {
                            theme.memory_border
                        } else {
                            theme.border_subtle
                        }),
                    ))
                }),
        );
    }

    if view.wiki_tab == WikiTab::Graph {
        // The map wants the whole window, and scrolling moves it instead of the page.
        let map = super::knowledge_graph::render(view, profile, theme, entity.clone(), cx);
        return v_flex()
            .id("wiki-view")
            .size_full()
            .bg(theme.canvas_bg)
            .overflow_hidden()
            .child(header)
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .min_h(0.0)
                    .px(pad)
                    .py(14.0)
                    .gap(12.0)
                    .child(tab_bar)
                    .child(div().w_full().flex_1().min_h(0.0).child(map)),
            );
    }

    let mut body = v_flex()
        .w_full()
        .max_w(1180.0)
        .px(pad)
        .py(20.0)
        .gap(18.0)
        .child(kpi_strip)
        .child(tab_bar);

    if let Some((ok, msg)) = &view.noema_status_banner {
        let e_dismiss = entity.clone();
        body = body.child(
            h_flex()
                .id("wiki-noema-banner")
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(10.0)
                .items_center()
                .justify_between()
                .rounded(10.0)
                .bg(if *ok {
                    theme.memory_soft
                } else {
                    theme.status_rev_bg
                })
                .border_1()
                .border_color(if *ok {
                    theme.memory_border
                } else {
                    theme.kit.warning
                })
                .child(
                    h_flex()
                        .flex_1()
                        .min_w(0.0)
                        .gap(8.0)
                        .items_center()
                        .child(icons::shield(
                            15.0,
                            if *ok {
                                theme.memory_accent
                            } else {
                                theme.status_rev_fg
                            },
                        ))
                        .child(
                            text(msg.clone())
                                .size(12.5)
                                .weight(500)
                                .color(if *ok {
                                    theme.memory_accent
                                } else {
                                    theme.status_rev_fg
                                }),
                        ),
                )
                .child(icons::icon_button(
                    "wiki-banner-close",
                    icons::close(13.0, theme.kit.text_muted),
                    24.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_dismiss.update(app, |this, tcx| {
                            this.noema_status_banner = None;
                            tcx.notify();
                        });
                    },
                )),
        );
    }

    body = body.child(match view.wiki_tab {
        WikiTab::Spaces => render_spaces_tab(view, locale, compact, theme, entity.clone()),
        WikiTab::Cortex => render_cortex_tab(view, profile, locale, compact, theme, entity.clone()),
        WikiTab::Hippocampus => {
            render_hippocampus_tab(view, profile, locale, compact, theme, entity.clone())
        }
        WikiTab::PageIndex => {
            render_pageindex_tab(view, profile, compact, theme, entity.clone(), &page_index)
        }
        WikiTab::Graph => div(), // rendered above
        WikiTab::RecallAudit => render_recall_audit_tab(view, profile, locale, theme, entity.clone()),
    });

    v_flex()
        .id("wiki-view")
        .size_full()
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .child(header)
        .child(
            div().w_full().flex_1().min_h(0.0).child(
                VScroll::new(
                    "wiki-scroll-viewport",
                    view.main_scroll_y,
                    h_flex().w_full().justify_center().child(body),
                )
                .bg(theme.canvas_bg)
                .theme(theme.kit)
                .on_scroll(move |dy, max_s, _, app| {
                    e_scroll.update(app, |this, tcx| {
                        this.scroll_main_clamped(dy, max_s);
                        tcx.notify();
                    });
                }),
            ),
        )
}

#[allow(clippy::too_many_arguments)]
fn kpi_card(
    id: &'static str,
    icon: icons::SvgIcon,
    well_bg: Color,
    title: &'static str,
    value: String,
    subtitle: String,
    active: bool,
    compact: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    target_tab: WikiTab,
) -> Div {
    h_flex()
        .id(id)
        .when(compact, |d| d.w_full())
        .when(!compact, |d| d.flex_1().min_w(205.0))
        .p(14.0)
        .gap(12.0)
        .items_center()
        .rounded(10.0)
        .bg(if active {
            theme.callout_bg
        } else {
            theme.surface_card
        })
        .border_1()
        .border_color(if active {
            theme.kit.accent
        } else {
            theme.border_subtle
        })
        .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
        .cursor_pointer()
        .on_click(move |_, _, app| {
            entity.update(app, |this, tcx| {
                this.wiki_tab = target_tab;
                tcx.notify();
            });
        })
        .child(
            h_flex()
                .w(38.0)
                .h(38.0)
                .flex_shrink_0()
                .rounded(10.0)
                .bg(well_bg)
                .items_center()
                .justify_center()
                .child(icon),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text(title)
                                .size(12.0)
                                .weight(500)
                                .color(theme.kit.text_secondary),
                        )
                        .child(
                            text(value)
                                .size(17.0)
                                .weight(700)
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(text(subtitle).size(11.0).color(theme.kit.text_muted)),
        )
}

fn render_spaces_tab(
    view: &OpenLarkAppView,
    locale: Locale,
    compact: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_new_page = entity.clone();
    let active_space = view
        .active_wiki_space_id
        .and_then(|sid| view.snapshot.wiki_spaces.iter().find(|s| s.id == sid))
        .or_else(|| view.snapshot.wiki_spaces.first());
    let active_space_id = active_space.map(|s| s.id);
    let active_space_name = active_space
        .map(|s| s.name.clone())
        .unwrap_or_else(|| t(locale, "wiki.title").to_string());
    let active_space_desc = active_space
        .map(|s| s.description.clone())
        .unwrap_or_default();

    let mut spaces_grid = h_flex().w_full().gap(12.0).flex_wrap();
    for (idx, sp) in view.snapshot.wiki_spaces.iter().enumerate() {
        let active = active_space_id == Some(sp.id);
        let sid = sp.id;
        let e_sel = entity.clone();
        let mem_in_space = view
            .snapshot
            .noema
            .memories
            .iter()
            .filter(|m| m.status == NoemaMemoryStatus::Active && m.wiki_space_id == Some(sp.id))
            .count();
        spaces_grid = spaces_grid.child(
            v_flex()
                .id(("wiki-space-card", idx))
                .when(compact, |d| d.w_full())
                .when(!compact, |d| d.flex_1().min_w(260.0))
                .p(16.0)
                .gap(8.0)
                .overflow_hidden()
                .bg(if active {
                    theme.callout_bg
                } else {
                    theme.surface_card
                })
                .border_1()
                .border_color(if active {
                    theme.kit.accent
                } else {
                    theme.border_subtle
                })
                .rounded(10.0)
                .when(!active, |d| {
                    d.hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                })
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_sel.update(app, |this, tcx| {
                        this.active_wiki_space_id = Some(sid);
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .gap(8.0)
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w(0.0)
                                .overflow_hidden()
                                .gap(8.0)
                                .items_center()
                                .child(icons::wiki(16.0, theme.kit.accent))
                                .child(
                                    text(sp.name.clone())
                                        .size(15.0)
                                        .weight(700)
                                        .color(theme.kit.text_primary),
                                ),
                        )
                        .when(active, |d| {
                            d.child(
                                Badge::new(("wiki-sp-active", idx), t(locale, "common.current"))
                                    .variant(BadgeVariant::Accent)
                                    .theme(theme.kit),
                            )
                        }),
                )
                .child(
                    text(sp.description.clone())
                        .size(12.5)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    text(format!(
                        "{} docs · {} memories · {} members · {}",
                        sp.doc_count, mem_in_space, sp.member_count, sp.updated_at
                    ))
                    .size(11.5)
                    .color(theme.kit.text_muted),
                ),
        );
    }

    let wiki_docs: Vec<_> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .collect();

    let space_section_hdr = h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .flex_wrap()
        .gap(8.0)
        .child(
            v_flex()
                .gap(2.0)
                .child(
                    text(format!("{} ({})", active_space_name, wiki_docs.len()))
                        .size(15.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .when(!active_space_desc.is_empty(), |d| {
                    d.child(
                        text(active_space_desc)
                            .size(12.0)
                            .color(theme.kit.text_muted),
                    )
                }),
        )
        .child(
            Button::new("wiki-new-page-btn", t(locale, "wiki.new_page"))
                .secondary()
                .size(ButtonSize::Sm)
                .theme(theme.kit)
                .on_click(move |_, app| {
                    e_new_page.update(app, |this, tcx| {
                        this.create_new_item("未命名知识库页面", "doc", tcx);
                        if let Some(sid) = this.active_wiki_space_id {
                            if let Some(sp) = this
                                .snapshot
                                .wiki_spaces
                                .iter_mut()
                                .find(|s| s.id == sid)
                            {
                                sp.doc_count += 1;
                                sp.updated_at = "刚刚".to_string();
                            }
                        }
                        tcx.notify();
                    });
                }),
        );

    let mut docs_list = v_flex()
        .w_full()
        .rounded(10.0)
        .border_1()
        .border_color(theme.border_subtle)
        .bg(theme.surface_card)
        .overflow_hidden();

    let last_doc = wiki_docs.len().saturating_sub(1);
    for (idx, doc) in wiki_docs.into_iter().enumerate() {
        let did = doc.id;
        let e_open = entity.clone();
        let e_distill = entity.clone();
        let e_star = entity.clone();
        let e_ren = entity.clone();
        let ren_focus = view.rename_input.clone();
        docs_list = docs_list
            .child(
                h_flex()
                    .id(("wiki-doc-row", idx))
                    .w_full()
                    .h(52.0)
                    .px(12.0)
                    .gap(10.0)
                    .justify_between()
                    .items_center()
                    .hover(|s| s.bg(theme.hover_bg))
                    .child(
                        h_flex()
                            .id(("wiki-doc-open", idx))
                            .flex_1()
                            .min_w(0.0)
                            .gap(10.0)
                            .items_center()
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_open.update(app, |this, tcx| {
                                    this.open_doc(did, tcx);
                                    tcx.notify();
                                });
                            })
                            .child(icons::file_kind(&doc.kind, 18.0))
                            .child(
                                text(doc.title.clone())
                                    .size(13.5)
                                    .weight(500)
                                    .color(theme.kit.text_primary),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .gap(8.0)
                            .items_center()
                            .when(!compact, |d| {
                                d.child(
                                    text(format!("{} · {}", doc.location, doc.updated_at))
                                        .size(12.0)
                                        .color(theme.kit.text_muted),
                                )
                            })
                            .child(
                                h_flex()
                                    .id(("wiki-doc-distill", idx))
                                    .h(24.0)
                                    .px(8.0)
                                    .gap(4.0)
                                    .items_center()
                                    .rounded(999.0)
                                    .bg(theme.memory_soft)
                                    .border_1()
                                    .border_color(theme.memory_border)
                                    .hover(|s| s.bg(theme.active_bg))
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_distill.update(app, |this, tcx| {
                                            this.distill_doc_to_noema(did, tcx);
                                            tcx.notify();
                                        });
                                    })
                                    .child(icons::brain(11.5, theme.memory_accent))
                                    .child(
                                        text(t(locale, "noema.distill_btn"))
                                            .size(11.0)
                                            .weight(600)
                                            .color(theme.memory_accent),
                                    ),
                            )
                            .child(icons::icon_button(
                                ("wiki-doc-star", idx),
                                icons::star(doc.starred, 14.5, theme.kit.text_muted),
                                26.0,
                                theme.hover_bg,
                                move |_, _, app| {
                                    e_star.update(app, |this, tcx| {
                                        this.toggle_star(did, tcx);
                                        tcx.notify();
                                    });
                                },
                            ))
                            .when(!compact, |d| {
                                d.child(icons::icon_button(
                                    ("wiki-doc-ren", idx),
                                    icons::edit(14.0, theme.kit.text_muted),
                                    26.0,
                                    theme.hover_bg,
                                    move |_, win, app| {
                                        let fh = ren_focus.read(app).focus_handle().clone();
                                        e_ren.update(app, |this, tcx| {
                                            this.open_rename_dialog(did, tcx);
                                            tcx.notify();
                                        });
                                        win.focus(&fh);
                                    },
                                ))
                            }),
                    ),
            )
            .when(idx < last_doc, |d| {
                d.child(div().w_full().h(1.0).bg(theme.border_subtle))
            });
    }

    v_flex()
        .w_full()
        .gap(16.0)
        .child(spaces_grid)
        .child(space_section_hdr)
        .child(docs_list)
}

fn render_cortex_tab(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    locale: Locale,
    compact: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let mem_inp = view.noema_memory_input.clone();
    let tag_inp = view.noema_tags_input.clone();
    let e_submit = entity.clone();

    let mut kind_row = h_flex().gap(6.0).flex_wrap().items_center();
    for (i, kind) in [
        NoemaMemoryKind::Decision,
        NoemaMemoryKind::Fact,
        NoemaMemoryKind::Constraint,
        NoemaMemoryKind::Workflow,
        NoemaMemoryKind::Preference,
        NoemaMemoryKind::Warning,
    ]
    .into_iter()
    .enumerate()
    {
        let active = view.noema_new_kind == kind;
        let e_k = entity.clone();
        kind_row = kind_row.child(pill_choice(
            ("noema-new-kind", i),
            if locale == Locale::ZhCn {
                kind.label_zh()
            } else {
                kind.label_en()
            },
            active,
            theme,
            move |app| {
                e_k.update(app, |this, tcx| {
                    this.noema_new_kind = kind;
                    tcx.notify();
                });
            },
        ));
    }

    let mut scope_row = h_flex().gap(6.0).flex_wrap().items_center();
    for (i, scope) in NoemaScope::ALL.into_iter().enumerate() {
        let active = view.noema_new_scope == scope;
        let e_s = entity.clone();
        scope_row = scope_row.child(pill_choice(
            ("noema-new-scope", i),
            if locale == Locale::ZhCn {
                scope.label_zh()
            } else {
                scope.label_en()
            },
            active,
            theme,
            move |app| {
                e_s.update(app, |this, tcx| {
                    this.noema_new_scope = scope;
                    tcx.notify();
                });
            },
        ));
    }

    let mut sens_row = h_flex().gap(6.0).flex_wrap().items_center();
    for (i, sens) in NoemaSensitivity::SELECTABLE.into_iter().enumerate() {
        let active = view.noema_new_sensitivity == sens;
        let e_sv = entity.clone();
        sens_row = sens_row.child(pill_choice(
            ("noema-new-sens", i),
            if locale == Locale::ZhCn {
                sens.label_zh()
            } else {
                sens.label_en()
            },
            active,
            theme,
            move |app| {
                e_sv.update(app, |this, tcx| {
                    this.noema_new_sensitivity = sens;
                    tcx.notify();
                });
            },
        ));
    }

    let composer = v_flex()
        .id("wiki-noema-composer")
        .w_full()
        .p(16.0)
        .gap(12.0)
        .rounded(10.0)
        .bg(theme.surface_subtle)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .child(icons::brain(15.0, theme.memory_accent))
                        .child(
                            text("记录新记忆（自动经过安全网关与实体图谱提取）")
                                .size(13.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(
                    text(format!("策略：{}", view.snapshot.noema.write_policy.label_zh()))
                        .size(11.5)
                        .color(theme.memory_accent),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(
                    div()
                        .flex_1()
                        .min_w(240.0)
                        .child(Input::new("wiki-noema-mem-input", mem_inp.clone()).theme(theme.kit)),
                )
                .child(
                    div()
                        .when(compact, |d| d.w_full())
                        .when(!compact, |d| d.w(240.0))
                        .child(Input::new("wiki-noema-tags-input", tag_inp.clone()).theme(theme.kit)),
                )
                .child(
                    Button::new("wiki-noema-submit", t(locale, "noema.remember_btn"))
                        .primary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let body = mem_inp.read(app).value().to_string();
                            let tags = tag_inp.read(app).value().to_string();
                            e_submit.update(app, |this, tcx| {
                                let kind = this.noema_new_kind;
                                let scope = this.noema_new_scope;
                                let sens = this.noema_new_sensitivity;
                                this.submit_noema_memory(&body, kind, scope, sens, &tags, None, tcx);
                                tcx.notify();
                            });
                        }),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .gap(16.0)
                .flex_wrap()
                .items_center()
                .child(kind_row)
                .child(scope_row)
                .child(sens_row),
        );

    let mut filter_bar = h_flex().w_full().gap(6.0).flex_wrap().items_center();
    let e_all = entity.clone();
    filter_bar = filter_bar.child(pill_choice(
        "noema-filter-all",
        "全部类型",
        view.noema_kind_filter.is_none(),
        theme,
        move |app| {
            e_all.update(app, |this, tcx| {
                this.noema_kind_filter = None;
                tcx.notify();
            });
        },
    ));
    for (i, kind) in NoemaMemoryKind::ALL.into_iter().enumerate() {
        let active = view.noema_kind_filter == Some(kind);
        let e_fk = entity.clone();
        filter_bar = filter_bar.child(pill_choice(
            ("noema-filter-kind", i),
            if locale == Locale::ZhCn {
                kind.label_zh()
            } else {
                kind.label_en()
            },
            active,
            theme,
            move |app| {
                e_fk.update(app, |this, tcx| {
                    this.noema_kind_filter = Some(kind);
                    tcx.notify();
                });
            },
        ));
    }

    let memories: Vec<&NoemaMemoryRecord> = view
        .snapshot
        .noema
        .active_memories()
        .into_iter()
        .filter(|m| view.noema_kind_filter.is_none_or(|k| m.kind == k))
        .collect();

    let wrap_units = ((profile.viewport_width - if compact { 80.0 } else { 380.0 }) / 7.2)
        .floor()
        .clamp(30.0, 128.0) as usize;

    let mut list = v_flex().w_full().gap(10.0);
    for (idx, mem) in memories.iter().enumerate() {
        let mid = mem.id.clone();
        let e_forget = entity.clone();
        let e_doc = entity.clone();
        let (k_bg, k_fg) = kind_badge_colors(mem.kind, theme);

        list = list.child(
            v_flex()
                .id(("noema-mem-card", idx))
                .w_full()
                .p(16.0)
                .gap(10.0)
                .rounded(10.0)
                .bg(theme.surface_card)
                .border_1()
                .border_color(theme.border_subtle)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .flex_wrap()
                        .gap(8.0)
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .flex_wrap()
                                .child(tag_pill(mem.kind.label_zh(), k_bg, k_fg))
                                .child(tag_pill(
                                    mem.scope.label_zh(),
                                    theme.surface_subtle,
                                    theme.kit.text_secondary,
                                ))
                                .child(tag_pill(
                                    mem.sensitivity.label_zh(),
                                    theme.surface_subtle,
                                    theme.kit.text_muted,
                                ))
                                .child(
                                    text(format!("{} · 召回 {} 次", mem.id, mem.use_count))
                                        .size(11.0)
                                        .color(theme.kit.text_muted),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap(8.0)
                                .items_center()
                                .when_some(mem.source_doc_id, |d, doc_id| {
                                    let title = mem
                                        .source_doc_title
                                        .clone()
                                        .unwrap_or_else(|| format!("文档 #{doc_id}"));
                                    d.child(
                                        h_flex()
                                            .id(("noema-mem-src", idx))
                                            .h(24.0)
                                            .px(8.0)
                                            .gap(4.0)
                                            .items_center()
                                            .rounded(6.0)
                                            .bg(theme.surface_subtle)
                                            .border_1()
                                            .border_color(theme.border_subtle)
                                            .cursor_pointer()
                                            .hover(|s| s.border_color(theme.kit.accent))
                                            .on_click(move |_, _, app| {
                                                e_doc.update(app, |this, tcx| {
                                                    this.open_doc(doc_id, tcx);
                                                    tcx.notify();
                                                });
                                            })
                                            .child(icons::doc_color(12.0))
                                            .child(
                                                text(title)
                                                    .size(11.0)
                                                    .color(theme.kit.text_primary),
                                            ),
                                    )
                                })
                                .child(
                                    Button::new(("noema-mem-forget", idx), t(locale, "noema.forget"))
                                        .ghost()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            let id = mid.clone();
                                            e_forget.update(app, |this, tcx| {
                                                this.forget_noema_memory(&id, false, tcx);
                                                tcx.notify();
                                            });
                                        }),
                                ),
                        ),
                )
                .child(wrapped_text(
                    &mem.body,
                    wrap_units,
                    13.5,
                    theme.kit.text_primary,
                    400,
                ))
                .when(!mem.entities.is_empty() || !mem.tags.is_empty() || !mem.links.is_empty(), |d| {
                    let mut meta = h_flex().w_full().gap(6.0).flex_wrap().items_center();
                    for ent in &mem.entities {
                        meta = meta.child(tag_pill(
                            &format!("@{ent}"),
                            theme.memory_soft,
                            theme.memory_accent,
                        ));
                    }
                    for tag in &mem.tags {
                        meta = meta.child(tag_pill(
                            &format!("#{tag}"),
                            theme.surface_subtle,
                            theme.kit.text_secondary,
                        ));
                    }
                    for link in &mem.links {
                        meta = meta.child(tag_pill(
                            &format!("{} -> {}", link.rel, link.target),
                            theme.active_bg,
                            theme.kit.accent,
                        ));
                    }
                    d.child(meta)
                }),
        );
    }

    v_flex().w_full().gap(14.0).child(composer).child(filter_bar).child(list)
}

fn render_hippocampus_tab(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    locale: Locale,
    compact: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let mut policy_bar = h_flex()
        .w_full()
        .p(14.0)
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .rounded(10.0)
        .bg(theme.surface_subtle)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .child(icons::shield(16.0, theme.status_done_fg))
                .child(
                    text("密钥自动拦截网关已开启 · 写入策略：")
                        .size(13.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                ),
        );

    let mut policy_btns = h_flex().gap(6.0).flex_wrap();
    for (id, pol) in [
        ("wiki-policy-review", NoemaWritePolicy::ReviewRequired),
        ("wiki-policy-auto", NoemaWritePolicy::AutoAccept),
        ("wiki-policy-readonly", NoemaWritePolicy::ReadOnly),
    ] {
        let active = view.snapshot.noema.write_policy == pol;
        let e_pol = entity.clone();
        policy_btns = policy_btns.child(pill_choice(
            id,
            if locale == Locale::ZhCn {
                pol.label_zh()
            } else {
                pol.label_en()
            },
            active,
            theme,
            move |app| {
                e_pol.update(app, |this, tcx| {
                    this.set_noema_write_policy(pol, tcx);
                    tcx.notify();
                });
            },
        ));
    }
    policy_bar = policy_bar.child(policy_btns);

    let pending = view.snapshot.noema.pending_candidates();
    let wrap_units = ((profile.viewport_width - if compact { 80.0 } else { 380.0 }) / 7.2)
        .floor()
        .clamp(30.0, 128.0) as usize;

    let mut list = v_flex().w_full().gap(12.0);
    if pending.is_empty() {
        list = list.child(
            v_flex()
                .w_full()
                .p(36.0)
                .gap(8.0)
                .items_center()
                .rounded(10.0)
                .border_1()
                .border_color(theme.border_subtle)
                .bg(theme.surface_subtle)
                .child(icons::inbox(24.0, theme.kit.text_muted))
                .child(
                    text("海马体队列暂无待审核记忆")
                        .size(14.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text("你可以在文档内点击「沉淀到 Noema 记忆」或在皮层页面提交新记忆。")
                        .size(12.0)
                        .color(theme.kit.text_muted),
                ),
        );
    } else {
        let active_memories = view.snapshot.noema.active_memories();
        for (idx, cand) in pending.iter().enumerate() {
            let cid = cand.id.clone();
            let cid_acc = cid.clone();
            let cid_edit = cid.clone();
            let cid_save = cid.clone();
            let cid_cancel = cid.clone();
            let cid_merge = cid.clone();
            let cid_rej = cid.clone();
            let e_acc = entity.clone();
            let e_edit = entity.clone();
            let e_save = entity.clone();
            let e_cancel = entity.clone();
            let e_merge = entity.clone();
            let e_rej = entity.clone();
            let is_editing = view.noema_editing_candidate_id.as_deref() == Some(cand.id.as_str());
            let cand_body_init = cand.body.clone();
            let edit_inp = view.noema_edit_input.clone();
            let edit_inp_save = view.noema_edit_input.clone();

            let merge_target = cand
                .conflict_with_id
                .clone()
                .or_else(|| {
                    active_memories
                        .iter()
                        .find(|m| {
                            m.entities
                                .iter()
                                .any(|e| cand.entities.iter().any(|ce| ce.eq_ignore_ascii_case(e)))
                        })
                        .map(|m| m.id.clone())
                });

            let conflict_mem = cand
                .conflict_with_id
                .as_ref()
                .and_then(|oid| active_memories.iter().find(|m| m.id == *oid).copied());

            let (k_bg, k_fg) = kind_badge_colors(cand.kind, theme);

            let mut card = v_flex()
                .id(("noema-cand-card", idx))
                .w_full()
                .p(16.0)
                .gap(10.0)
                .rounded(10.0)
                .bg(theme.surface_card)
                .border_1()
                .border_color(if conflict_mem.is_some() {
                    theme.status_rev_fg
                } else {
                    theme.border_subtle
                })
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .flex_wrap()
                        .gap(8.0)
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .flex_wrap()
                                .child(tag_pill(cand.kind.label_zh(), k_bg, k_fg))
                                .child(tag_pill(
                                    cand.scope.label_zh(),
                                    theme.surface_subtle,
                                    theme.kit.text_secondary,
                                ))
                                .child(tag_pill(
                                    &format!("新颖度 {:.0}%", cand.novelty * 100.0),
                                    theme.active_bg,
                                    theme.kit.accent,
                                ))
                                .when_some(cand.source_doc_title.as_ref(), |d, src| {
                                    d.child(tag_pill(
                                        src,
                                        theme.surface_subtle,
                                        theme.kit.text_secondary,
                                    ))
                                }),
                        )
                        .child(
                            text(format!("{} · {}", cand.id, cand.created_at))
                                .size(11.0)
                                .color(theme.kit.text_muted),
                        ),
                );

            if is_editing {
                card = card.child(
                    h_flex()
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w(0.0)
                                .child(Input::new("noema-edit-input", edit_inp.clone()).theme(theme.kit)),
                        )
                        .child(
                            Button::new(("noema-cand-save-edit", idx), t(locale, "common.save"))
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    let updated = edit_inp_save.read(app).value().to_string();
                                    let id = cid_save.clone();
                                    e_save.update(app, |this, tcx| {
                                        this.review_noema_candidate(
                                            &id,
                                            NoemaReviewAction::Edit {
                                                body: updated,
                                                reason: "manual_edit".to_string(),
                                            },
                                            tcx,
                                        );
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new(("noema-cand-cancel-edit", idx), t(locale, "common.cancel"))
                                .ghost()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    let _ = &cid_cancel;
                                    e_cancel.update(app, |this, tcx| {
                                        this.noema_editing_candidate_id = None;
                                        tcx.notify();
                                    });
                                }),
                        ),
                );
            } else {
                card = card.child(wrapped_text(
                    &cand.body,
                    wrap_units,
                    13.5,
                    theme.kit.text_primary,
                    400,
                ));
            }

            if let Some(old) = conflict_mem {
                card = card.child(
                    v_flex()
                        .w_full()
                        .p(10.0)
                        .gap(4.0)
                        .rounded(8.0)
                        .bg(theme.status_rev_bg)
                        .child(
                            text(format!(
                                "检测到与既有记忆 {} 冲突（通过后将自动归档旧记忆并记录 supersedes 链接）：",
                                old.id
                            ))
                            .size(11.5)
                            .weight(600)
                            .color(theme.status_rev_fg),
                        )
                        .child(
                            text(old.body.clone())
                                .size(11.5)
                                .color(theme.kit.text_secondary),
                        ),
                );
            }

            card = card.child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap(8.0)
                    .child(
                        h_flex()
                            .gap(6.0)
                            .flex_wrap()
                            .children(cand.entities.iter().map(|e| {
                                tag_pill(&format!("@{e}"), theme.memory_soft, theme.memory_accent)
                            }))
                            .children(cand.tags.iter().map(|t_str| {
                                tag_pill(
                                    &format!("#{t_str}"),
                                    theme.surface_subtle,
                                    theme.kit.text_secondary,
                                )
                            })),
                    )
                    .child(
                        h_flex()
                            .gap(6.0)
                            .items_center()
                            .child(
                                Button::new(("noema-cand-accept", idx), t(locale, "noema.accept"))
                                    .primary()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        let id = cid_acc.clone();
                                        e_acc.update(app, |this, tcx| {
                                            this.review_noema_candidate(
                                                &id,
                                                NoemaReviewAction::Accept,
                                                tcx,
                                            );
                                            tcx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Button::new(("noema-cand-edit", idx), t(locale, "noema.edit"))
                                    .secondary()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |win, app| {
                                        let id = cid_edit.clone();
                                        let body = cand_body_init.clone();
                                        let fh = edit_inp.read(app).focus_handle().clone();
                                        edit_inp.update(app, |inp, icx| {
                                            inp.set_value(body);
                                            icx.notify();
                                        });
                                        e_edit.update(app, |this, tcx| {
                                            this.noema_editing_candidate_id = Some(id);
                                            tcx.notify();
                                        });
                                        win.focus(&fh);
                                    }),
                            )
                            .when_some(merge_target, |d, tid| {
                                d.child(
                                    Button::new(("noema-cand-merge", idx), t(locale, "noema.merge"))
                                        .secondary()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            let id = cid_merge.clone();
                                            let target_id = tid.clone();
                                            e_merge.update(app, |this, tcx| {
                                                this.review_noema_candidate(
                                                    &id,
                                                    NoemaReviewAction::Merge {
                                                        target_memory_id: target_id,
                                                        reason: "merge_related".to_string(),
                                                    },
                                                    tcx,
                                                );
                                                tcx.notify();
                                            });
                                        }),
                                )
                            })
                            .child(
                                Button::new(("noema-cand-reject", idx), t(locale, "noema.reject"))
                                    .ghost()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        let id = cid_rej.clone();
                                        e_rej.update(app, |this, tcx| {
                                            this.review_noema_candidate(
                                                &id,
                                                NoemaReviewAction::Reject {
                                                    reason: "manual_reject".to_string(),
                                                },
                                                tcx,
                                            );
                                            tcx.notify();
                                        });
                                    }),
                            ),
                    ),
            );

            list = list.child(card);
        }
    }

    v_flex().w_full().gap(14.0).child(policy_bar).child(list)
}

fn render_pageindex_tab(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    compact: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    catalog: &NoemaPageIndex,
) -> Div {
    let locale = view.admin_extras.locale;
    let mut llm_wiki = LlmWiki::from_workspace_snapshot(
        &view.snapshot.docs,
        &view.snapshot.doc_contents,
        &view.snapshot.noema,
    );
    let lint_report = llm_wiki.lint(None, Some(&view.snapshot.noema), "live");

    let e_toggle = entity.clone();
    let top_bar = h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .flex_wrap()
        .gap(8.0)
        .child(
            v_flex()
                .gap(2.0)
                .child(
                    text(format!(
                        "Noema PageIndex 主题目录（{} 个实体主题页）",
                        catalog.pages.len()
                    ))
                    .size(14.5)
                    .weight(600)
                    .color(theme.kit.text_primary),
                )
                .child(
                    text("按实体与关键词自动聚合跨文档记忆，支撑零向量多跳图谱召回。")
                        .size(12.0)
                        .color(theme.kit.text_muted),
                ),
        )
        .child(
            Button::new(
                "wiki-toggle-index-md",
                if view.noema_show_index_md {
                    "切换卡片视图"
                } else {
                    "查看 index.md"
                },
            )
            .secondary()
            .size(ButtonSize::Sm)
            .theme(theme.kit)
            .on_click(move |_, app| {
                e_toggle.update(app, |this, tcx| {
                    this.noema_show_index_md = !this.noema_show_index_md;
                    tcx.notify();
                });
            }),
        );

    let health_badge = if lint_report.healthy {
        tag_pill(
            t(locale, "wiki.llm_healthy"),
            theme.status_done_bg,
            theme.status_done_fg,
        )
    } else {
        tag_pill(
            &format!("{} issues", lint_report.issues.len()),
            theme.status_rev_bg,
            theme.status_rev_fg,
        )
    };
    let llm_health_strip = h_flex()
        .id("wiki-llm-health-strip")
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .flex_wrap()
        .rounded(8.0)
        .bg(theme.surface_subtle)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .flex_wrap()
                .child(icons::network(14.0, theme.memory_accent))
                .child(
                    text(format!(
                        "{}: {} pages · {} [[links]] · KG {} nodes / {} edges",
                        t(locale, "wiki.llm_health_label"),
                        lint_report.total_pages,
                        lint_report.total_links,
                        llm_wiki.knowledge_graph.nodes.len(),
                        llm_wiki.knowledge_graph.edges.len(),
                    ))
                    .size(12.0)
                    .weight(600)
                    .color(theme.kit.text_primary),
                )
                .child(health_badge),
        )
        .child(
            text(t(locale, "wiki.llm_reverse_hint"))
                .size(11.5)
                .color(theme.kit.text_muted),
        );

    if view.noema_show_index_md {
        let md = format!(
            "{}\n\n---\n\n{}\n\n---\n\n{}",
            catalog.to_markdown(),
            llm_wiki.schema_markdown.trim_end(),
            llm_wiki.render_log_md().trim_end()
        );
        let wrap_units = ((profile.viewport_width - if compact { 60.0 } else { 360.0 }) / 7.2)
            .floor()
            .clamp(30.0, 120.0) as usize;
        return v_flex()
            .w_full()
            .gap(14.0)
            .child(top_bar)
            .child(llm_health_strip)
            .child(
                v_flex()
                    .id("noema-index-md-box")
                    .w_full()
                    .p(16.0)
                    .rounded(10.0)
                    .bg(theme.surface_subtle)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .child(wrapped_text(
                        &md,
                        wrap_units,
                        12.5,
                        theme.kit.text_primary,
                        400,
                    )),
            );
    }

    let selected_title = view
        .noema_selected_page
        .as_deref()
        .filter(|t| catalog.pages.iter().any(|p| p.title == *t))
        .or_else(|| catalog.pages.first().map(|p| p.title.as_str()));

    let mut pages_grid = h_flex().w_full().gap(10.0).flex_wrap();
    for (idx, page) in catalog.pages.iter().enumerate() {
        let active = selected_title == Some(page.title.as_str());
        let title_copy = page.title.clone();
        let e_sel = entity.clone();
        pages_grid = pages_grid.child(
            v_flex()
                .id(("noema-page-card", idx))
                .when(compact, |d| d.w_full())
                .when(!compact, |d| d.w(265.0))
                .p(14.0)
                .gap(8.0)
                .rounded(10.0)
                .bg(if active {
                    theme.memory_soft
                } else {
                    theme.surface_card
                })
                .border_1()
                .border_color(if active {
                    theme.memory_accent
                } else {
                    theme.border_subtle
                })
                .hover(|s| s.border_color(theme.memory_accent))
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    let t_name = title_copy.clone();
                    e_sel.update(app, |this, tcx| {
                        this.noema_selected_page = Some(t_name);
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(icons::network(14.0, theme.memory_accent))
                                .child(
                                    text(page.title.clone())
                                        .size(14.0)
                                        .weight(700)
                                        .color(theme.kit.text_primary),
                                ),
                        )
                        .child(tag_pill(
                            &format!("{} 条", page.memory_ids.len()),
                            theme.surface_subtle,
                            theme.memory_accent,
                        )),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap(4.0)
                        .flex_wrap()
                        .children(page.keywords.iter().take(5).map(|kw| {
                            tag_pill(kw, theme.surface_subtle, theme.kit.text_secondary)
                        })),
                ),
        );
    }

    let mut out = v_flex()
        .w_full()
        .gap(14.0)
        .child(top_bar)
        .child(llm_health_strip)
        .child(pages_grid);
    if let Some(sel_page) = selected_title.and_then(|t| catalog.pages.iter().find(|p| p.title == t)) {
        let active_mems = view.snapshot.noema.active_memories();
        let page_mems: Vec<&NoemaMemoryRecord> = sel_page
            .memory_ids
            .iter()
            .filter_map(|id| active_mems.iter().find(|m| m.id == *id).copied())
            .collect();

        let mut detail = v_flex()
            .id("noema-page-detail")
            .w_full()
            .p(16.0)
            .gap(10.0)
            .rounded(10.0)
            .bg(theme.surface_subtle)
            .border_1()
            .border_color(theme.border_subtle)
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap(8.0)
                    .child(
                        text(format!("主题页：{}（{} 条关联记忆）", sel_page.title, page_mems.len()))
                            .size(14.5)
                            .weight(700)
                            .color(theme.kit.text_primary),
                    )
                    .child(
                        h_flex()
                            .gap(6.0)
                            .flex_wrap()
                            .children(sel_page.linked_doc_ids.iter().enumerate().map(|(di, did)| {
                                let doc_id = *did;
                                let doc_title = view
                                    .snapshot
                                    .docs
                                    .iter()
                                    .find(|d| d.id == doc_id)
                                    .map(|d| d.title.clone())
                                    .unwrap_or_else(|| format!("文档 #{doc_id}"));
                                let e_open = entity.clone();
                                h_flex()
                                    .id(("noema-page-doc", di))
                                    .h(24.0)
                                    .px(8.0)
                                    .gap(4.0)
                                    .items_center()
                                    .rounded(6.0)
                                    .bg(theme.surface_card)
                                    .border_1()
                                    .border_color(theme.border_subtle)
                                    .cursor_pointer()
                                    .hover(|s| s.border_color(theme.kit.accent))
                                    .on_click(move |_, _, app| {
                                        e_open.update(app, |this, tcx| {
                                            this.open_doc(doc_id, tcx);
                                            tcx.notify();
                                        });
                                    })
                                    .child(icons::doc_color(12.0))
                                    .child(text(doc_title).size(11.0).color(theme.kit.text_primary))
                            })),
                    ),
            );

        for (mi, mem) in page_mems.iter().enumerate() {
            let (k_bg, k_fg) = kind_badge_colors(mem.kind, theme);
            detail = detail.child(
                h_flex()
                    .id(("noema-page-mem", mi))
                    .w_full()
                    .p(12.0)
                    .gap(10.0)
                    .items_start()
                    .rounded(8.0)
                    .bg(theme.surface_card)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .child(tag_pill(mem.kind.label_zh(), k_bg, k_fg))
                    .child(
                        div()
                            .flex_1()
                            .min_w(0.0)
                            .child(text(mem.body.clone()).size(13.0).color(theme.kit.text_primary)),
                    ),
            );
        }
        out = out.child(detail);
    }

    out
}

fn render_recall_audit_tab(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let recall_inp = view.noema_recall_input.clone();
    let recall_inp_enter = view.noema_recall_input.clone();
    let e_run = entity.clone();
    let e_enter = entity.clone();

    let mut search_box = v_flex()
        .w_full()
        .p(16.0)
        .gap(10.0)
        .rounded(10.0)
        .bg(theme.surface_subtle)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            text("Noema 3路融合召回调试（BM25 词法 + PageIndex 主题页 + 多跳实体图谱 · RRF）")
                .size(13.5)
                .weight(600)
                .color(theme.kit.text_primary),
        )
        .child(
            h_flex()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w(0.0)
                        .on_key_down(move |ev, _, app| {
                            if ev.keystroke.key == "enter" {
                                let q = recall_inp_enter.read(app).value().to_string();
                                e_enter.update(app, |this, tcx| {
                                    this.run_noema_recall(&q, tcx);
                                    tcx.notify();
                                });
                                true
                            } else {
                                false
                            }
                        })
                        .child(Input::new("wiki-recall-input", recall_inp.clone()).theme(theme.kit)),
                )
                .child(
                    Button::new("wiki-recall-run", t(locale, "noema.recall_run"))
                        .primary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let q = recall_inp.read(app).value().to_string();
                            e_run.update(app, |this, tcx| {
                                this.run_noema_recall(&q, tcx);
                                tcx.notify();
                            });
                        }),
                ),
        );

    let mut quick = h_flex().w_full().gap(6.0).flex_wrap().items_center();
    for (qi, qp) in ["CRDT 水位线", "WebGPU 架构", "Q4 营收", "Axum MCP"].into_iter().enumerate() {
        let e_q = entity.clone();
        quick = quick.child(pill_choice(
            ("wiki-recall-preset", qi),
            qp,
            false,
            theme,
            move |app| {
                e_q.update(app, |this, tcx| {
                    this.run_noema_recall(qp, tcx);
                    tcx.notify();
                });
            },
        ));
    }
    search_box = search_box.child(quick);

    let default_pack = if view.noema_last_recall.is_none() {
        Some(fusion_recall(&view.snapshot.noema, "CRDT 同步架构", 1200, 6))
    } else {
        None
    };
    let pack = view
        .noema_last_recall
        .as_ref()
        .or(default_pack.as_ref());

    let wrap_units = ((profile.viewport_width - 360.0) / 7.2).floor().clamp(28.0, 120.0) as usize;
    let mut hits_col = v_flex().w_full().gap(10.0);
    if let Some(pack) = pack {
        hits_col = hits_col.child(
            text(format!(
                "查询「{}」命中 {} / {} 条记忆 · 估算 {} tokens · 引擎 {}",
                pack.query,
                pack.hits.len(),
                pack.total_memories,
                pack.used_tokens,
                pack.engine
            ))
            .size(12.0)
            .color(theme.kit.text_muted),
        );
        for (idx, hit) in pack.hits.iter().enumerate() {
            let (k_bg, k_fg) = kind_badge_colors(hit.memory.kind, theme);
            hits_col = hits_col.child(
                v_flex()
                    .id(("noema-recall-hit", idx))
                    .w_full()
                    .p(14.0)
                    .gap(8.0)
                    .rounded(10.0)
                    .bg(theme.surface_card)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap(6.0)
                            .child(
                                h_flex()
                                    .gap(6.0)
                                    .items_center()
                                    .flex_wrap()
                                    .child(tag_pill(hit.memory.kind.label_zh(), k_bg, k_fg))
                                    .children(hit.sources.iter().map(|s| {
                                        tag_pill(s, theme.memory_soft, theme.memory_accent)
                                    }))
                                    .children(hit.explanation.iter().take(3).map(|e| {
                                        tag_pill(e, theme.surface_subtle, theme.kit.text_secondary)
                                    })),
                            )
                            .child(
                                text(format!("RRF {:.4}", hit.score))
                                    .size(11.5)
                                    .weight(700)
                                    .color(theme.kit.accent),
                            ),
                    )
                    .child(wrapped_text(
                        &hit.memory.body,
                        wrap_units,
                        13.0,
                        theme.kit.text_primary,
                        400,
                    )),
            );
        }
    }

    let mut audit_card = v_flex()
        .id("noema-audit-card")
        .w_full()
        .rounded(10.0)
        .border_1()
        .border_color(theme.border_subtle)
        .bg(theme.surface_card)
        .overflow_hidden()
        .child(
            h_flex()
                .w_full()
                .h(38.0)
                .px(14.0)
                .items_center()
                .justify_between()
                .bg(theme.surface_subtle)
                .child(
                    text("Noema 无载荷审计日志 (Payload-Free Audit)")
                        .size(12.5)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    text(format!("{} 条记录", view.snapshot.noema.audit_log.len()))
                        .size(11.5)
                        .color(theme.kit.text_muted),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.border_subtle));

    for (ai, entry) in view.snapshot.noema.audit_log.iter().take(10).enumerate() {
        audit_card = audit_card.child(
            h_flex()
                .id(("noema-audit-row", ai))
                .w_full()
                .px(14.0)
                .py(9.0)
                .gap(10.0)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w(0.0)
                        .gap(8.0)
                        .items_center()
                        .child(tag_pill(
                            &entry.action,
                            theme.surface_subtle,
                            theme.kit.text_primary,
                        ))
                        .when_some(entry.target_id.as_ref(), |d, tid| {
                            d.child(text(tid.clone()).size(11.5).color(theme.kit.accent))
                        })
                        .when_some(entry.reason.as_ref(), |d, r| {
                            d.child(text(r.clone()).size(11.5).color(theme.kit.text_muted))
                        }),
                )
                .child(
                    text(format!("{} · {}", entry.actor, entry.created_at))
                        .size(11.0)
                        .color(theme.kit.text_muted),
                ),
        );
    }

    v_flex()
        .w_full()
        .gap(16.0)
        .child(search_box)
        .child(hits_col)
        .child(audit_card)
}

fn pill_choice(
    id: impl Into<ElementId>,
    label: &str,
    active: bool,
    theme: OpenLarkTheme,
    on_press: impl Fn(&mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .h(28.0)
        .px(10.0)
        .items_center()
        .rounded(999.0)
        .bg(if active {
            theme.memory_soft
        } else {
            theme.surface_card
        })
        .border_1()
        .border_color(if active {
            theme.memory_accent
        } else {
            theme.border_subtle
        })
        .cursor_pointer()
        .hover(|s| s.border_color(theme.memory_accent))
        .on_click(move |_, _, app| on_press(app))
        .child(
            text(label)
                .size(12.0)
                .weight(if active { 600 } else { 400 })
                .color(if active {
                    theme.memory_accent
                } else {
                    theme.kit.text_secondary
                }),
        )
}

fn tag_pill(label: &str, bg: Color, fg: Color) -> Div {
    div()
        .px(8.0)
        .py(3.0)
        .flex_shrink_0()
        .rounded(999.0)
        .bg(bg)
        .child(text(label).size(11.0).weight(600).color(fg))
}

fn kind_badge_colors(kind: NoemaMemoryKind, theme: OpenLarkTheme) -> (Color, Color) {
    match kind.badge_tone() {
        "accent" => (theme.active_bg, theme.kit.accent),
        "warning" => (theme.status_rev_bg, theme.status_rev_fg),
        "danger" => (Color::rgba_u8(245, 74, 69, 0.14), theme.kit.destructive),
        "memory" => (theme.memory_soft, theme.memory_accent),
        _ => (theme.status_done_bg, theme.status_done_fg),
    }
}
