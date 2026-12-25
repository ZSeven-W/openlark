use std::cell::Cell;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::model::NavModule;
use openlark_core::noema::{NoemaMemoryKind, NoemaScope, NoemaSensitivity};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::{OpenLarkAppView, WikiTab};
use crate::i18n::t;
use crate::icons;
use crate::text_wrap::{wrapped_markdown, wrapped_text};
use crate::theme::OpenLarkTheme;

thread_local! {
    static AI_SCROLL_Y: Cell<f32> = const { Cell::new(0.0) };
}

pub fn render_ai_panel(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    compact_drawer: bool,
    window: &Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 96.0);
    let e_model = entity.clone();
    let e_p0 = entity.clone();
    let e_p1 = entity.clone();
    let e_p2 = entity.clone();
    let e_p3 = entity.clone();
    let e_clear = entity.clone();
    let e_send = entity.clone();
    let e_enter = entity.clone();
    let e_close = entity.clone();
    let e_scroll = entity.clone();
    let e_go_noema = entity.clone();
    let ai_input = view.ai_input.clone();
    let ai_input_enter = view.ai_input.clone();

    let scroll_y = AI_SCROLL_Y.with(|c| c.get());
    let avail_w = if compact_drawer {
        340.0_f32.min(profile.viewport_width)
    } else {
        crate::shell::workspace_width(view, profile).min(860.0)
    };
    let wrap_units = ((avail_w - 86.0) / 7.2).floor().clamp(24.0, 108.0) as usize;
    let active_mem_cnt = view.snapshot.noema.active_memory_count();
    let pending_mem_cnt = view.snapshot.noema.pending_candidate_count();
    let has_conversation = view.snapshot.ai_turns.len() > 1;

    let header = v_flex()
        .w_full()
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .pl(if compact_drawer { 14.0 } else { 24.0 } + extra_pl)
                .pr(if compact_drawer { 14.0 } else { 24.0 } + extra_pr)
                .pt(view.titlebar_inset + 12.0)
                .pb(12.0)
                .items_center()
                .justify_between()
                .gap(8.0)
                .child(
                    h_flex()
                        .gap(8.0)
                        .items_center()
                        .min_w(0.0)
                        .when(!compact_drawer, |d| {
                            d.when_some(
                                super::collapsed_sidebar_button(
                                    view,
                                    profile,
                                    theme,
                                    entity.clone(),
                                ),
                                |d, btn| d.child(btn),
                            )
                        })
                        .child(
                            h_flex()
                                .w(28.0)
                                .h(28.0)
                                .flex_shrink_0()
                                .rounded(8.0)
                                .bg(theme.active_bg)
                                .items_center()
                                .justify_center()
                                .child(icons::sparkles(15.0, theme.kit.accent)),
                        )
                        .child(
                            text("OpenLark 知识库 AI 问答")
                                .size(15.0)
                                .weight(700)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            div()
                                .px(8.0)
                                .py(3.0)
                                .rounded(999.0)
                                .bg(theme.active_bg)
                                .child(
                                    text(view.knowledge_model.label())
                                        .size(11.0)
                                        .weight(600)
                                        .color(theme.kit.accent),
                                ),
                        )
                        .when(!compact_drawer, |d| {
                            d.child(
                                h_flex()
                                    .id("ai-noema-mem-pill")
                                    .h(24.0)
                                    .px(9.0)
                                    .gap(5.0)
                                    .items_center()
                                    .rounded(999.0)
                                    .bg(theme.memory_soft)
                                    .border_1()
                                    .border_color(theme.memory_border)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.active_bg))
                                    .on_click(move |_, _, app| {
                                        e_go_noema.update(app, |this, tcx| {
                                            this.wiki_tab = WikiTab::Cortex;
                                            this.switch_module(NavModule::Wiki);
                                            tcx.notify();
                                        });
                                    })
                                    .child(icons::brain(12.0, theme.memory_accent))
                                    .child(
                                        text(format!("{active_mem_cnt} 条皮层记忆"))
                                            .size(11.0)
                                            .weight(600)
                                            .color(theme.memory_accent),
                                    ),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .child(icons::icon_button(
                            "knowledge-configure",
                            icons::settings(16.0, theme.kit.text_secondary),
                            30.0,
                            theme.hover_bg,
                            move |_, _, app| {
                                e_model.update(app, |v, cx| {
                                    v.workspace_ai_open = false;
                                    v.ai_drawer_open = false;
                                    v.open_settings(crate::views::settings::SettingsPage::Knowledge, cx);
                                });
                            },
                        ).a11y_label("配置知识库问答模型"))
                        .when(has_conversation, |d| {
                            d.child(
                                Button::new("ai-clear-btn", t(locale, "common.clear"))
                                    .ghost()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        AI_SCROLL_Y.with(|c| c.set(0.0));
                                        e_clear.update(app, |this, tcx| {
                                            this.snapshot.ai_turns.truncate(1);
                                            tcx.notify();
                                        });
                                    }),
                            )
                        })
                        .when(compact_drawer, |d| {
                            d.child(icons::icon_button(
                                "ai-close-btn",
                                icons::close(14.0, theme.kit.text_muted),
                                28.0,
                                theme.hover_bg,
                                move |_, _, app| {
                                    e_close.update(app, |this, tcx| {
                                        this.ai_drawer_open = false;
                                        tcx.notify();
                                    });
                                },
                            ))
                        }),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.border_subtle));

    let mut turns_inner = v_flex()
        .w_full()
        .when(!compact_drawer, |d| d.max_w(860.0))
        .px(if compact_drawer { 14.0 } else { 24.0 })
        .py(18.0)
        .gap(14.0);

    for (idx, turn) in view.snapshot.ai_turns.iter().enumerate() {
        let is_user = turn.role == "user";
        if is_user {
            turns_inner = turns_inner.child(
                h_flex().w_full().justify_end().child(
                    v_flex()
                        .id(("ai-turn", idx))
                        .max_w((avail_w - 84.0).max(200.0))
                        .px(14.0)
                        .py(10.0)
                        .gap(4.0)
                        .rounded(12.0)
                        .bg(theme.callout_bg)
                        .border_1()
                        .border_color(theme.callout_border)
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(
                                    text("你")
                                        .size(11.5)
                                        .weight(700)
                                        .color(theme.kit.accent),
                                )
                                .child(
                                    text(turn.created_at.clone())
                                        .size(10.5)
                                        .color(theme.kit.text_muted),
                                ),
                        )
                        .child(wrapped_text(
                            &turn.content,
                            wrap_units.saturating_sub(6),
                            13.0,
                            theme.kit.text_primary,
                            400,
                        )),
                ),
            );
            continue;
        }

        let e_save_mem = entity.clone();
        let save_body = turn
            .content
            .lines()
            .filter(|l| !l.trim().is_empty())
            .take(3)
            .collect::<Vec<_>>()
            .join(" ");

        let doc_cites: Vec<_> = turn
            .citations
            .iter()
            .filter(|c| c.source_type != "memory")
            .collect();
        let mem_cites: Vec<_> = turn
            .citations
            .iter()
            .filter(|c| c.source_type == "memory")
            .collect();

        turns_inner = turns_inner.child(
            v_flex()
                .id(("ai-turn", idx))
                .w_full()
                .p(16.0)
                .gap(10.0)
                .rounded(12.0)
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
                                .gap(7.0)
                                .items_center()
                                .child(
                                    h_flex()
                                        .w(22.0)
                                        .h(22.0)
                                        .rounded(11.0)
                                        .bg(theme.kit.accent)
                                        .items_center()
                                        .justify_center()
                                        .child(icons::sparkles(12.0, Color::WHITE)),
                                )
                                .child(
                                    text("OpenLark AI")
                                        .size(12.5)
                                        .weight(700)
                                        .color(theme.kit.text_primary),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap(8.0)
                                .items_center()
                                .when(idx > 0 && !save_body.trim().is_empty(), |d| {
                                    d.child(
                                        h_flex()
                                            .id(("ai-save-noema", idx))
                                            .h(22.0)
                                            .px(8.0)
                                            .gap(4.0)
                                            .items_center()
                                            .rounded(999.0)
                                            .bg(theme.memory_soft)
                                            .border_1()
                                            .border_color(theme.memory_border)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(theme.active_bg))
                                            .on_click(move |_, _, app| {
                                                let txt = save_body.clone();
                                                e_save_mem.update(app, |this, tcx| {
                                                    this.submit_noema_memory(
                                                        &txt,
                                                        NoemaMemoryKind::Fact,
                                                        NoemaScope::Project,
                                                        NoemaSensitivity::Internal,
                                                        "AI问答",
                                                        None,
                                                        tcx,
                                                    );
                                                    tcx.notify();
                                                });
                                            })
                                            .child(icons::brain(11.0, theme.memory_accent))
                                            .child(
                                                text(t(locale, "noema.save_to_memory"))
                                                    .size(10.5)
                                                    .weight(600)
                                                    .color(theme.memory_accent),
                                            ),
                                    )
                                })
                                .child(
                                    text(turn.created_at.clone())
                                        .size(10.5)
                                        .color(theme.kit.text_muted),
                                ),
                        ),
                )
                .child(wrapped_markdown(&turn.content, wrap_units, 13.5, theme))
                .when(!mem_cites.is_empty(), |d| {
                    let mut mrow = h_flex().w_full().gap(6.0).flex_wrap().pt(2.0);
                    for (mi, mc) in mem_cites.iter().enumerate() {
                        let e_mem_go = entity.clone();
                        let exp = mc.explain.first().cloned().unwrap_or_else(|| "RRF".into());
                        mrow = mrow.child(
                            h_flex()
                                .id(("ai-mem-cite", idx * 20 + mi))
                                .h(24.0)
                                .px(8.0)
                                .gap(5.0)
                                .items_center()
                                .rounded(6.0)
                                .bg(theme.memory_soft)
                                .border_1()
                                .border_color(theme.memory_border)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.active_bg))
                                .on_click(move |_, _, app| {
                                    e_mem_go.update(app, |this, tcx| {
                                        this.wiki_tab = WikiTab::Cortex;
                                        this.switch_module(NavModule::Wiki);
                                        tcx.notify();
                                    });
                                })
                                .child(icons::brain(11.5, theme.memory_accent))
                                .child(
                                    text(mc.title.clone())
                                        .size(11.0)
                                        .weight(600)
                                        .color(theme.memory_accent),
                                )
                                .child(
                                    text(exp)
                                        .size(10.0)
                                        .color(theme.kit.text_muted),
                                ),
                        );
                    }
                    d.child(mrow)
                })
                .when(!doc_cites.is_empty(), |d| {
                    let mut cites = h_flex().w_full().gap(6.0).flex_wrap().pt(2.0);
                    for (ci, c) in doc_cites.iter().enumerate() {
                        let e_cite = entity.clone();
                        let src_id = c.source_id;
                        let is_design = c.source_type == "design";
                        let kind = if is_design {
                            "design"
                        } else {
                            view.snapshot
                                .docs
                                .iter()
                                .find(|doc| doc.id == src_id)
                                .map(|doc| doc.kind.as_str())
                                .unwrap_or("doc")
                        };
                        cites = cites.child(
                            h_flex()
                                .id(("ai-cite", idx * 20 + ci))
                                .h(24.0)
                                .px(8.0)
                                .gap(5.0)
                                .items_center()
                                .rounded(6.0)
                                .bg(theme.surface_card)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_cite.update(app, |this, tcx| {
                                        if is_design {
                                            this.switch_module(NavModule::Design);
                                        } else {
                                            this.open_doc(src_id, tcx);
                                        }
                                        tcx.notify();
                                    });
                                })
                                .child(icons::file_kind(kind, 12.0))
                                .child(
                                    text(c.title.clone())
                                        .size(11.5)
                                        .color(theme.kit.text_primary),
                                ),
                        );
                    }
                    d.child(cites)
                }),
        );
    }

    if !has_conversation || compact_drawer {
        let prompt_card = |id: &'static str,
                           kind: &str,
                           title: &'static str,
                           desc: &'static str,
                           prompt: &'static str,
                           e_target: Entity<OpenLarkAppView>| {
            v_flex()
                .id(id)
                .when(!compact_drawer, |d| d.flex_1().min_w(210.0))
                .when(compact_drawer, |d| d.w_full())
                .p(12.0)
                .gap(4.0)
                .rounded(10.0)
                .bg(theme.surface_card)
                .border_1()
                .border_color(theme.border_subtle)
                .hover(|s| s.bg(theme.active_bg).border_color(theme.kit.accent))
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_target.update(app, |this, tcx| {
                        this.ask_ai(prompt, tcx);
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .child(icons::file_kind(kind, 14.0))
                        .child(
                            text(title)
                                .size(13.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(
                    text(desc)
                        .size(11.5)
                        .color(theme.kit.text_muted),
                )
        };

        let prompt_grid = if compact_drawer {
            v_flex()
                .w_full()
                .gap(8.0)
                .child(prompt_card("ai-q-weekly", "doc", "总结本周核心进展", "汇总同步服务与协同内核文档", "总结本周核心进展", e_p0))
                .child(prompt_card("ai-q-sync", "doc", "梳理 P2 同步设计", "提取 CRDT 水位线与重连机制", "梳理 P2 同步服务设计", e_p1))
                .child(prompt_card("ai-q-sheet", "sheet", "分析 Q4 营收表", "拆解 D6 联动总营收与产品线", "分析 Q4 营收表", e_p2))
                .child(prompt_card("ai-q-arch", "board", "解读四端架构", "回顾纯 Rust Jian UI 与 Axum 方案", "OpenLark Jian UI 四端架构", e_p3))
        } else {
            v_flex()
                .w_full()
                .gap(10.0)
                .child(
                    h_flex()
                        .w_full()
                        .gap(10.0)
                        .child(prompt_card("ai-q-weekly", "doc", "总结本周核心进展", "汇总同步服务与协同内核文档", "总结本周核心进展", e_p0))
                        .child(prompt_card("ai-q-sync", "doc", "梳理 P2 同步设计", "提取 CRDT 水位线与重连机制", "梳理 P2 同步服务设计", e_p1)),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap(10.0)
                        .child(prompt_card("ai-q-sheet", "sheet", "分析 Q4 营收表", "拆解 D6 联动总营收与产品线", "分析 Q4 营收表", e_p2))
                        .child(prompt_card("ai-q-arch", "board", "解读四端架构", "回顾纯 Rust Jian UI 与 Axum 方案", "OpenLark Jian UI 四端架构", e_p3)),
                )
        };

        turns_inner = turns_inner.child(
            v_flex()
                .w_full()
                .gap(8.0)
                .child(
                    text("推荐提问")
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_muted),
                )
                .child(prompt_grid),
        );
    }

    let scroll_body = if compact_drawer {
        turns_inner
    } else {
        h_flex().w_full().justify_center().child(turns_inner)
    };

    let turns_col = div().w_full().flex_1().min_h(0.0).child(
        VScroll::new("ai-turns-list", scroll_y, scroll_body)
            .theme(theme.kit)
            .on_scroll(move |dy, max_s, _, app| {
                AI_SCROLL_Y.with(|c| {
                    let next = (c.get() - dy).clamp(0.0, max_s.max(0.0));
                    c.set(next);
                });
                e_scroll.update(app, |_, tcx| tcx.notify());
            }),
    );

    let composer_inner = v_flex()
        .w_full()
        .when(!compact_drawer, |d| d.max_w(860.0))
        .px(if compact_drawer { 12.0 } else { 24.0 })
        .py(12.0)
        .gap(8.0)
        .child(
            h_flex()
                .w_full()
                .p(8.0)
                .gap(8.0)
                .items_center()
                .rounded(12.0)
                .bg(theme.surface_card)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    div()
                        .flex_1()
                        .min_w(0.0)
                        .on_key_down(move |ev, _, app| {
                            if ev.keystroke.key == "enter" {
                                let q = ai_input_enter.read(app).value().to_string();
                                e_enter.update(app, |this, tcx| {
                                    this.ask_ai(&q, tcx);
                                    tcx.notify();
                                });
                                true
                            } else {
                                false
                            }
                        })
                        .child(Input::new("ai-ask-input", ai_input.clone()).theme(theme.kit)),
                )
                .child(
                    Button::new("ai-ask-send", "提问")
                        .primary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let q = ai_input.read(app).value().to_string();
                            e_send.update(app, |this, tcx| {
                                this.ask_ai(&q, tcx);
                                tcx.notify();
                            });
                        }),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .px(4.0)
                .justify_between()
                .items_center()
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .child(icons::brain(12.0, theme.memory_accent))
                        .child(
                            text(format!(
                                "Noema 3路融合召回已启用 · {active_mem_cnt} 条皮层记忆 · {pending_mem_cnt} 条待审核"
                            ))
                            .size(11.0)
                            .color(theme.kit.text_muted),
                        ),
                ),
        );

    let composer = v_flex()
        .w_full()
        .bg(theme.canvas_bg)
        .child(div().w_full().h(1.0).bg(theme.border_subtle))
        .child(if compact_drawer {
            composer_inner
        } else {
            h_flex().w_full().justify_center().child(composer_inner)
        });

    v_flex()
        .id("ai-panel")
        .size_full()
        .bg(theme.canvas_bg)
        .child(header)
        .child(turns_col)
        .child(composer)
}
