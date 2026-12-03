use std::cell::Cell;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::OpenLarkAppView;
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
    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 96.0);
    let e_p0 = entity.clone();
    let e_p1 = entity.clone();
    let e_p2 = entity.clone();
    let e_p3 = entity.clone();
    let e_clear = entity.clone();
    let e_send = entity.clone();
    let e_enter = entity.clone();
    let e_close = entity.clone();
    let e_scroll = entity.clone();
    let ai_input = view.ai_input.clone();
    let ai_input_enter = view.ai_input.clone();

    let scroll_y = AI_SCROLL_Y.with(|c| c.get());
    let wrap_units = if compact_drawer || profile.mode == LayoutMode::Compact {
        26
    } else {
        56
    };

    let header = v_flex()
        .w_full()
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .pl(14.0 + extra_pl)
                .pr(14.0 + extra_pr)
                .pt(view.titlebar_inset + 10.0)
                .pb(10.0)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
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
                        .child(icons::sparkles(15.0, theme.kit.accent))
                        .child(
                            text("OpenLark知识库 AI 问答")
                                .size(14.5)
                                .weight(700)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            Badge::new("ai-rag-badge", "Rust RAG")
                                .variant(BadgeVariant::Accent)
                                .theme(theme.kit),
                        ),
                )
                .child(
                    h_flex()
                        .gap(4.0)
                        .items_center()
                        .when(view.snapshot.ai_turns.len() > 1, |d| {
                            d.child(
                                Button::new("ai-clear-btn", "清空对话")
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
                                26.0,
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
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    let prompts = v_flex()
        .w_full()
        .child(
            h_flex()
                .w_full()
                .px(14.0)
                .py(8.0)
                .gap(6.0)
                .flex_wrap()
                .child(
                    Button::new("ai-q-weekly", "总结本周核心进展")
                        .secondary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_p0.update(app, |this, tcx| {
                                this.ask_ai("总结本周核心进展", tcx);
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("ai-q-sync", "梳理 P2 同步设计")
                        .secondary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_p1.update(app, |this, tcx| {
                                this.ask_ai("梳理 P2 同步服务设计", tcx);
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("ai-q-sheet", "分析 Q4 营收表")
                        .secondary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_p2.update(app, |this, tcx| {
                                this.ask_ai("分析 Q4 营收表", tcx);
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("ai-q-arch", "解读四端架构")
                        .secondary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_p3.update(app, |this, tcx| {
                                this.ask_ai("OpenLark Jian UI 四端架构", tcx);
                                tcx.notify();
                            });
                        }),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    let mut turns_inner = v_flex()
        .w_full()
        .p(14.0)
        .gap(10.0);

    for (idx, turn) in view.snapshot.ai_turns.iter().enumerate() {
        let is_user = turn.role == "user";
        turns_inner = turns_inner.child(
            v_flex()
                .id(("ai-turn", idx))
                .w_full()
                .p(12.0)
                .gap(6.0)
                .rounded(10.0)
                .bg(if is_user {
                    theme.callout_bg
                } else {
                    theme.sidebar_bg
                })
                .border_1()
                .border_color(if is_user {
                    theme.callout_border
                } else {
                    theme.kit.border
                })
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            h_flex()
                                .gap(5.0)
                                .items_center()
                                .when(!is_user, |d| {
                                    d.child(icons::sparkles(12.0, theme.kit.accent))
                                })
                                .child(
                                    text(if is_user { "你" } else { "OpenLark AI" })
                                        .size(11.5)
                                        .weight(700)
                                        .color(theme.kit.accent),
                                ),
                        )
                        .child(
                            text(turn.created_at.clone())
                                .size(10.5)
                                .color(theme.kit.text_muted),
                        ),
                )
                .when(is_user, |d| {
                    d.child(wrapped_text(
                        &turn.content,
                        wrap_units,
                        13.0,
                        theme.kit.text_primary,
                        400,
                    ))
                })
                .when(!is_user, |d| {
                    d.child(wrapped_markdown(&turn.content, wrap_units, 13.0, theme))
                })
                .when(!turn.citations.is_empty(), |d| {
                    let mut cites = h_flex().w_full().gap(5.0).flex_wrap().pt(2.0);
                    for (ci, c) in turn.citations.iter().enumerate() {
                        let e_cite = entity.clone();
                        let src_id = c.source_id;
                        let kind = view
                            .snapshot
                            .docs
                            .iter()
                            .find(|doc| doc.id == src_id)
                            .map(|doc| doc.kind.as_str())
                            .unwrap_or("doc");
                        cites = cites.child(
                            h_flex()
                                .id(("ai-cite", idx * 20 + ci))
                                .h(24.0)
                                .px(8.0)
                                .gap(5.0)
                                .items_center()
                                .rounded(6.0)
                                .bg(theme.canvas_bg)
                                .border_1()
                                .border_color(theme.kit.border)
                                .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_cite.update(app, |this, tcx| {
                                        this.open_doc(src_id, tcx);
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

    let turns_col = div().w_full().flex_1().min_h(0.0).child(
        VScroll::new("ai-turns-list", scroll_y, turns_inner)
            .theme(theme.kit)
            .on_scroll(move |dy, max_s, _, app| {
                AI_SCROLL_Y.with(|c| {
                    let next = (c.get() - dy).clamp(0.0, max_s.max(0.0));
                    c.set(next);
                });
                e_scroll.update(app, |_, tcx| tcx.notify());
            }),
    );

    let composer = v_flex()
        .w_full()
        .bg(theme.canvas_bg)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            h_flex()
                .w_full()
                .p(12.0)
                .gap(8.0)
                .items_center()
                .child(
                    div()
                        .flex_1()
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
        );

    v_flex()
        .id("ai-panel")
        .size_full()
        .bg(theme.canvas_bg)
        .child(header)
        .child(prompts)
        .child(turns_col)
        .child(composer)
}
