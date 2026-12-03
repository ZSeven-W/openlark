use std::collections::HashSet;

use jian_kit::prelude::*;
use jian_kit::{parse_inline_spans, InlineSpan};
use jian_ui::prelude::*;

use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::OpenLarkAppView;
use crate::block_editor::{all_slash_menu_items, BlockKind, CalloutTone, DocBlock};
use crate::caret_text::CaretTextLine;
use crate::icons;
use crate::text_wrap::wrapped_text;
use crate::theme::OpenLarkTheme;
use crate::views::doc_extras::{self, RemoteDocCursor};

struct CoverPreset {
    bg: Color,
    accent: Color,
    label: &'static str,
}

const COVER_PRESETS: [CoverPreset; 4] = [
    CoverPreset {
        bg: Color::rgb_u8(225, 236, 255),
        accent: Color::rgb_u8(20, 86, 240),
        label: "晴空蓝",
    },
    CoverPreset {
        bg: Color::rgb_u8(237, 232, 255),
        accent: Color::rgb_u8(128, 70, 243),
        label: "极光紫",
    },
    CoverPreset {
        bg: Color::rgb_u8(255, 241, 224),
        accent: Color::rgb_u8(237, 109, 12),
        label: "晨光橙",
    },
    CoverPreset {
        bg: Color::rgb_u8(227, 246, 234),
        accent: Color::rgb_u8(0, 180, 42),
        label: "森林绿",
    },
];

/// Authentic OpenLark WYSIWYG Block Document Editor matching
/// `apps/web/src/pages/doc-page.tsx` and `apps/web/src/editor/editor.tsx`.
pub fn render_doc_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let meta = view
        .snapshot
        .docs
        .iter()
        .find(|d| d.id == view.active_doc_id);
    let content = view
        .snapshot
        .doc_contents
        .iter()
        .find(|c| c.doc_id == view.active_doc_id);

    let title = meta
        .map(|m| m.title.clone())
        .unwrap_or_else(|| "未命名文档".to_string());
    let creator = meta.map(|m| m.creator_name.as_str()).unwrap_or("Kay");
    let updated_at = meta.map(|m| m.updated_at.as_str()).unwrap_or("刚刚");
    let revision = content.map(|c| c.revision).unwrap_or(1);
    let comments = content.map(|c| c.comments.clone()).unwrap_or_default();
    let dark = matches!(
        theme.kit.mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    );

    let active_block = view
        .active_block_id
        .and_then(|aid| view.doc_blocks.iter().find(|b| b.id == aid));
    let active_kind = active_block.map(|b| b.kind);
    let active_callout = active_block
        .filter(|b| b.kind == BlockKind::Callout)
        .map(|b| (b.id, b.callout_tone));

    let compact = profile.mode == LayoutMode::Compact;
    let format_bar = render_format_bar(
        view,
        compact,
        theme,
        &title,
        comments.len(),
        active_kind,
        active_callout,
        entity.clone(),
    );

    let mut workspace_row = h_flex().w_full().flex_1().overflow_hidden();

    // Optional left Document Outline panel
    if view.doc_outline_open && !compact {
        workspace_row = workspace_row
            .child(render_outline_panel(view, theme, entity.clone()))
            .child(div().w(1.0).h_full().bg(theme.kit.border));
    }

    // Center white scrollable WYSIWYG canvas
    let e_scroll = entity.clone();
    let canvas_col = render_document_canvas(
        view,
        profile,
        theme,
        dark,
        &title,
        creator,
        updated_at,
        revision,
        window,
        entity.clone(),
    );

    workspace_row = workspace_row.child(
        div().flex_1().h_full().min_w(0.0).child(
            VScroll::new("doc-scroll-viewport", view.main_scroll_y, canvas_col)
                .bg(theme.canvas_bg)
                .theme(theme.kit)
                .on_scroll(move |dy, max_s, _, app| {
                    e_scroll.update(app, |this, tcx| {
                        this.scroll_main_clamped(dy, max_s);
                        tcx.notify();
                    });
                }),
        ),
    );

    // Optional right Comments side pane
    if view.doc_comments_open {
        workspace_row = workspace_row
            .child(div().w(1.0).h_full().bg(theme.kit.border))
            .child(render_comments_pane(view, theme, &comments, entity.clone()));
    }

    // Optional right Cloud Docs extras drawer (History/Diff, Track Changes, Backlinks, Offline Drafts)
    if let Some(extra_pane) = doc_extras::render_doc_extra_side_panel(view, theme, entity.clone()) {
        workspace_row = workspace_row
            .child(div().w(1.0).h_full().bg(theme.kit.border))
            .child(extra_pane);
    }

    let mut root = v_flex()
        .id("doc-view")
        .size_full()
        .bg(theme.canvas_bg)
        .child(format_bar)
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    if !compact {
        root = root
            .child(doc_extras::render_doc_extras_toolbar(
                view,
                theme,
                entity.clone(),
            ))
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    if view.doc_extras.find_bar_open {
        root = root.child(doc_extras::render_doc_find_replace_bar(
            view,
            theme,
            entity.clone(),
        ));
    }

    // Lock status banner matching `apps/web/src/pages/doc-page.tsx`
    if view.doc_locked {
        let e_unlock = entity.clone();
        let lock_border = if dark {
            Color::rgba_u8(51, 112, 255, 0.30)
        } else {
            Color::rgb_u8(220, 230, 255)
        };
        root = root
            .child(
                h_flex()
                    .id("doc-lock-banner")
                    .w_full()
                    .px(16.0)
                    .py(5.0)
                    .items_center()
                    .justify_between()
                    .bg(if dark {
                        Color::rgba_u8(51, 112, 255, 0.14)
                    } else {
                        Color::rgb_u8(242, 246, 255)
                    })
                    .child(
                        h_flex()
                            .gap(6.0)
                            .items_center()
                            .child(icons::lock(true, 13.0, theme.kit.accent))
                            .child(
                                text("当前文档已锁定，暂不可编辑，防止误操作修改内容。")
                                    .size(12.0)
                                    .color(theme.kit.accent),
                            ),
                    )
                    .child(
                        h_flex()
                            .id("doc-unlock-btn")
                            .h(22.0)
                            .px(8.0)
                            .items_center()
                            .rounded(4.0)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.active_bg))
                            .on_click(move |_, _, app| {
                                e_unlock.update(app, |this, tcx| {
                                    this.doc_locked = false;
                                    tcx.notify();
                                });
                            })
                            .child(
                                text("解除锁定")
                                    .size(12.0)
                                    .weight(500)
                                    .color(theme.kit.accent),
                            ),
                    ),
            )
            .child(div().w_full().h(1.0).bg(lock_border));
    }

    root = root.child(workspace_row);

    // Floating `/` Slash Command Menu anchored via deferred Portal (flips above near bottom)
    if let Some(slash_bid) = view.slash_menu_block_id {
        if let Some((block_idx, block)) = view
            .doc_blocks
            .iter()
            .enumerate()
            .find(|(_, b)| b.id == slash_bid)
        {
            root = root.child(render_slash_menu_portal(
                view,
                block,
                block_idx,
                profile,
                theme,
                window,
                entity.clone(),
            ));
        }
    }

    // Floating drag-handle Block Action Menu anchored via deferred Portal (flips above near bottom)
    if let Some(menu_bid) = view.block_menu_id {
        if let Some((block_idx, _)) = view
            .doc_blocks
            .iter()
            .enumerate()
            .find(|(_, b)| b.id == menu_bid)
        {
            root = root.child(render_block_action_menu_portal(
                view,
                menu_bid,
                block_idx,
                profile,
                theme,
                window,
                entity,
            ));
        }
    }

    root
}

#[allow(clippy::too_many_arguments)]
fn render_format_bar(
    view: &OpenLarkAppView,
    compact: bool,
    theme: OpenLarkTheme,
    title: &str,
    comment_count: usize,
    active_kind: Option<BlockKind>,
    active_callout: Option<(u64, CalloutTone)>,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_outline = entity.clone();
    let e_undo = entity.clone();
    let e_redo = entity.clone();
    let e_cover = entity.clone();
    let e_cmt = entity.clone();
    let e_ai = entity.clone();
    let e_lock = entity.clone();
    let e_save = entity.clone();
    let title_for_ai = title.to_string();
    let can_undo = view.can_undo_active() && !view.doc_locked;
    let can_redo = view.can_redo_active() && !view.doc_locked;
    let locked = view.doc_locked;

    let kind_pills: [(BlockKind, &str); 4] = [
        (BlockKind::Paragraph, "正文"),
        (BlockKind::Heading1, "H1"),
        (BlockKind::Heading2, "H2"),
        (BlockKind::Heading3, "H3"),
    ];

    let mut left_group = h_flex().gap(4.0).items_center().flex_wrap();

    if !compact {
        left_group = left_group
            .child(
                h_flex()
                    .id("doc-outline-toggle")
                    .h(26.0)
                    .px(7.0)
                    .gap(5.0)
                    .items_center()
                    .rounded(5.0)
                    .cursor_pointer()
                    .when(view.doc_outline_open, |d| d.bg(theme.active_bg))
                    .when(!view.doc_outline_open, |d| d.hover(|s| s.bg(theme.hover_bg)))
                    .on_click(move |_, _, app| {
                        e_outline.update(app, |this, tcx| {
                            this.doc_outline_open = !this.doc_outline_open;
                            tcx.notify();
                        });
                    })
                    .child(icons::outline(
                        14.0,
                        if view.doc_outline_open {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        },
                    ))
                    .child(
                        text("目录")
                            .size(12.0)
                            .weight(if view.doc_outline_open { 600 } else { 400 })
                            .color(if view.doc_outline_open {
                                theme.kit.accent
                            } else {
                                theme.kit.text_secondary
                            }),
                    ),
            )
            .child(div().w(1.0).h(16.0).mx(3.0).bg(theme.kit.border));
    }

    left_group = left_group
        .child(
            h_flex()
                .id("doc-undo-btn")
                .h(26.0)
                .px(7.0)
                .items_center()
                .justify_center()
                .rounded(5.0)
                .cursor(if can_undo {
                    CursorStyle::Pointer
                } else {
                    CursorStyle::NotAllowed
                })
                .opacity(if can_undo { 1.0 } else { 0.45 })
                .hover(move |s| {
                    if can_undo {
                        s.bg(theme.hover_bg)
                    } else {
                        s
                    }
                })
                .on_click(move |_, _, app| {
                    e_undo.update(app, |this, tcx| {
                        if !this.doc_locked {
                            this.undo_active_module(tcx);
                            tcx.notify();
                        }
                    });
                })
                .child(
                    text("撤销")
                        .size(12.0)
                        .weight(500)
                        .color(theme.kit.text_secondary),
                ),
        )
        .child(
            h_flex()
                .id("doc-redo-btn")
                .h(26.0)
                .px(7.0)
                .items_center()
                .justify_center()
                .rounded(5.0)
                .cursor(if can_redo {
                    CursorStyle::Pointer
                } else {
                    CursorStyle::NotAllowed
                })
                .opacity(if can_redo { 1.0 } else { 0.45 })
                .hover(move |s| {
                    if can_redo {
                        s.bg(theme.hover_bg)
                    } else {
                        s
                    }
                })
                .on_click(move |_, _, app| {
                    e_redo.update(app, |this, tcx| {
                        if !this.doc_locked {
                            this.redo_active_module(tcx);
                            tcx.notify();
                        }
                    });
                })
                .child(
                    text("重做")
                        .size(12.0)
                        .weight(500)
                        .color(theme.kit.text_secondary),
                ),
        )
        .child(div().w(1.0).h(16.0).mx(3.0).bg(theme.kit.border));

    for (idx, (kind, label)) in kind_pills.iter().enumerate() {
        let is_active = active_kind == Some(*kind);
        let k = *kind;
        let target_id = view.active_block_id;
        let e_k = entity.clone();
        left_group = left_group.child(
            h_flex()
                .id(("doc-fmt-text", idx))
                .h(26.0)
                .px(7.0)
                .items_center()
                .justify_center()
                .rounded(5.0)
                .opacity(if locked { 0.45 } else { 1.0 })
                .cursor(if locked {
                    CursorStyle::NotAllowed
                } else {
                    CursorStyle::Pointer
                })
                .when(is_active, |d| d.bg(theme.active_bg))
                .when(!is_active && !locked, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, win, app| {
                    e_k.update(app, |this, tcx| {
                        if this.doc_locked {
                            return;
                        }
                        if let Some(bid) = target_id {
                            this.convert_block_kind(bid, k, Some(win), tcx);
                        } else {
                            let last_id = this.doc_blocks.last().map(|b| b.id);
                            this.insert_block_after(last_id, k, Some(win), tcx);
                        }
                        tcx.notify();
                    });
                })
                .child(
                    text(*label)
                        .size(12.0)
                        .weight(if is_active { 700 } else { 500 })
                        .color(if is_active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        }),
                ),
        );
    }

    left_group = left_group.child(div().w(1.0).h(16.0).mx(3.0).bg(theme.kit.border));

    let icon_kinds = [
        BlockKind::Todo,
        BlockKind::Bullet,
        BlockKind::Ordered,
        BlockKind::Callout,
        BlockKind::Quote,
        BlockKind::Code,
        BlockKind::Divider,
    ];
    for (idx, kind) in icon_kinds.iter().enumerate() {
        let is_active = active_kind == Some(*kind);
        let k = *kind;
        let target_id = view.active_block_id;
        let e_k = entity.clone();
        let ic_color = if is_active {
            theme.kit.accent
        } else {
            theme.kit.text_secondary
        };
        left_group = left_group.child(
            h_flex()
                .id(("doc-fmt-ic", idx))
                .w(26.0)
                .h(26.0)
                .items_center()
                .justify_center()
                .rounded(5.0)
                .opacity(if locked { 0.45 } else { 1.0 })
                .cursor(if locked {
                    CursorStyle::NotAllowed
                } else {
                    CursorStyle::Pointer
                })
                .when(is_active, |d| d.bg(theme.active_bg))
                .when(!is_active && !locked, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, win, app| {
                    e_k.update(app, |this, tcx| {
                        if this.doc_locked {
                            return;
                        }
                        if let Some(bid) = target_id {
                            this.convert_block_kind(bid, k, Some(win), tcx);
                        } else {
                            let last_id = this.doc_blocks.last().map(|b| b.id);
                            this.insert_block_after(last_id, k, Some(win), tcx);
                        }
                        tcx.notify();
                    });
                })
                .child(block_kind_icon(k, 14.0, ic_color, theme)),
        );
    }

    if let Some((bid, current_tone)) = active_callout {
        left_group = left_group.child(div().w(1.0).h(16.0).mx(4.0).bg(theme.kit.border));
        for (ti, tone) in CalloutTone::ALL.iter().enumerate() {
            let t = *tone;
            let e_tone = entity.clone();
            let pal = t.palette(false);
            let selected = t == current_tone;
            left_group = left_group.child(
                h_flex()
                    .id(("doc-callout-tone", ti))
                    .w(20.0)
                    .h(20.0)
                    .items_center()
                    .justify_center()
                    .rounded(999.0)
                    .opacity(if locked { 0.45 } else { 1.0 })
                    .cursor(if locked {
                        CursorStyle::NotAllowed
                    } else {
                        CursorStyle::Pointer
                    })
                    .when(selected, |d| d.border_1().border_color(pal.accent))
                    .on_click(move |_, _, app| {
                        e_tone.update(app, |this, tcx| {
                            if !this.doc_locked {
                                this.set_callout_tone(bid, t, tcx);
                                tcx.notify();
                            }
                        });
                    })
                    .child(div().w(12.0).h(12.0).rounded(999.0).bg(pal.accent)),
            );
        }
    }

    let e_insert_op = entity.clone();
    left_group = left_group
        .child(div().w(1.0).h(16.0).mx(3.0).bg(theme.kit.border))
        .child(
            h_flex()
                .id("doc-insert-openpencil-btn")
                .h(26.0)
                .px(8.0)
                .gap(5.0)
                .items_center()
                .rounded(5.0)
                .border_1()
                .border_color(theme.kit.border)
                .opacity(if locked { 0.45 } else { 1.0 })
                .cursor(if locked {
                    CursorStyle::NotAllowed
                } else {
                    CursorStyle::Pointer
                })
                .when(!locked, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_insert_op.update(app, |this, tcx| {
                        if !this.doc_locked {
                            this.insert_openpencil_block(
                                Some(openlark_core::openpencil::OpTemplateKind::UiCard),
                                true,
                                tcx,
                            );
                            tcx.notify();
                        }
                    });
                })
                .child(icons::design_color(14.0))
                .when(!compact, |d| {
                    d.child(
                        text("插入设计稿")
                            .size(12.0)
                            .weight(500)
                            .color(theme.kit.text_primary),
                    )
                }),
        );

    let right_group = h_flex()
        .gap(6.0)
        .items_center()
        .when(!compact, |d| {
            d.child(
                h_flex()
                    .id("doc-cover-btn")
                    .h(26.0)
                    .px(8.0)
                    .gap(5.0)
                    .items_center()
                    .rounded(5.0)
                    .opacity(if locked { 0.45 } else { 1.0 })
                    .cursor(if locked {
                        CursorStyle::NotAllowed
                    } else {
                        CursorStyle::Pointer
                    })
                    .when(!locked, |d| d.hover(|s| s.bg(theme.hover_bg)))
                    .on_click(move |_, _, app| {
                        e_cover.update(app, |this, tcx| {
                            if !this.doc_locked {
                                this.cycle_doc_cover();
                                tcx.notify();
                            }
                        });
                    })
                    .child(icons::image_cover(14.0, theme.kit.text_secondary))
                    .child(
                        text(if view.doc_cover_idx.is_some() {
                            "更换封面"
                        } else {
                            "添加封面"
                        })
                        .size(12.0)
                        .color(theme.kit.text_secondary),
                    ),
            )
        })
        .child(
            h_flex()
                .id("doc-cmt-toggle")
                .h(26.0)
                .px(8.0)
                .gap(5.0)
                .items_center()
                .rounded(5.0)
                .cursor_pointer()
                .when(view.doc_comments_open, |d| d.bg(theme.active_bg))
                .when(!view.doc_comments_open, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_cmt.update(app, |this, tcx| {
                        this.doc_comments_open = !this.doc_comments_open;
                        tcx.notify();
                    });
                })
                .child(icons::comment(
                    13.5,
                    if view.doc_comments_open {
                        theme.kit.accent
                    } else {
                        theme.kit.text_secondary
                    },
                ))
                .child(
                    text(if comment_count > 0 {
                        format!("评论 {comment_count}")
                    } else {
                        "评论".to_string()
                    })
                    .size(12.0)
                    .color(if view.doc_comments_open {
                        theme.kit.accent
                    } else {
                        theme.kit.text_secondary
                    }),
                ),
        )
        .child(
            h_flex()
                .id("doc-ai-ask")
                .h(26.0)
                .px(8.0)
                .gap(5.0)
                .items_center()
                .rounded(5.0)
                .border_1()
                .border_color(theme.kit.border)
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    e_ai.update(app, |this, tcx| {
                        this.ai_drawer_open = true;
                        this.share_drawer_open = false;
                        this.ask_ai(&format!("总结文档《{title_for_ai}》"), tcx);
                        tcx.notify();
                    });
                })
                .child(icons::sparkles(13.0, theme.kit.accent))
                .child(
                    text("AI 写作")
                        .size(12.0)
                        .color(theme.kit.text_primary),
                ),
        )
        .child(
            h_flex()
                .id("doc-lock-btn")
                .h(26.0)
                .px(8.0)
                .gap(4.0)
                .items_center()
                .rounded(5.0)
                .cursor_pointer()
                .when(view.doc_locked, |d| d.bg(theme.active_bg))
                .when(!view.doc_locked, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_lock.update(app, |this, tcx| {
                        this.doc_locked = !this.doc_locked;
                        tcx.notify();
                    });
                })
                .child(icons::lock(
                    view.doc_locked,
                    13.0,
                    if view.doc_locked {
                        theme.kit.accent
                    } else {
                        theme.kit.text_secondary
                    },
                ))
                .when(!compact, |d| {
                    d.child(
                        text(if view.doc_locked { "已锁定" } else { "锁定" })
                            .size(12.0)
                            .color(if view.doc_locked {
                                theme.kit.accent
                            } else {
                                theme.kit.text_secondary
                            }),
                    )
                }),
        )
        .child(
            Button::new("doc-save-btn", "保存")
                .primary()
                .size(ButtonSize::Sm)
                .theme(theme.kit)
                .on_click(move |_, app| {
                    e_save.update(app, |this, tcx| {
                        this.save_active_doc(tcx);
                        tcx.notify();
                    });
                }),
        );

    h_flex()
        .id("doc-toolbar")
        .w_full()
        .min_h(38.0)
        .px(14.0)
        .py(5.0)
        .gap(8.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .bg(theme.canvas_bg)
        .child(left_group)
        .child(right_group)
}

fn render_outline_panel(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_close = entity.clone();
    let mut panel = v_flex()
        .id("doc-outline-panel")
        .w(220.0)
        .h_full()
        .p(12.0)
        .gap(4.0)
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .pb(6.0)
                .items_center()
                .justify_between()
                .child(
                    text("目录")
                        .size(12.5)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(icons::icon_button(
                    "doc-outline-close",
                    icons::close(13.0, theme.kit.text_muted),
                    22.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_close.update(app, |this, tcx| {
                            this.doc_outline_open = false;
                            tcx.notify();
                        });
                    },
                )),
        );

    let headings: Vec<&DocBlock> = view
        .doc_blocks
        .iter()
        .filter(|b| b.kind.is_heading() && !b.text.trim().is_empty())
        .collect();

    if headings.is_empty() {
        panel = panel.child(
            text("添加 H1 / H2 / H3 标题以生成目录")
                .size(12.0)
                .color(theme.kit.text_muted),
        );
    } else {
        for (i, h) in headings.into_iter().enumerate() {
            let bid = h.id;
            let active = view.active_block_id == Some(bid);
            let indent = match h.kind {
                BlockKind::Heading1 => 6.0,
                BlockKind::Heading2 => 16.0,
                _ => 26.0,
            };
            let e_focus = entity.clone();
            panel = panel.child(
                div()
                    .id(("outline-item", i))
                    .w_full()
                    .pl(indent)
                    .pr(8.0)
                    .py(5.0)
                    .rounded(5.0)
                    .cursor_pointer()
                    .when(active, |d| d.bg(theme.active_bg))
                    .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                    .on_click(move |_, win, app| {
                        e_focus.update(app, |this, tcx| {
                            if let Some(target_idx) =
                                this.doc_blocks.iter().position(|b| b.id == bid)
                            {
                                let est_y: f32 = this
                                    .doc_blocks
                                    .iter()
                                    .take(target_idx)
                                    .map(|b| match b.kind {
                                        BlockKind::Callout => 58.0,
                                        BlockKind::Heading1 => 48.0,
                                        BlockKind::Heading2 => 42.0,
                                        BlockKind::Heading3 => 36.0,
                                        BlockKind::Code => 72.0,
                                        _ => 32.0,
                                    })
                                    .sum();
                                this.main_scroll_y = (est_y - 40.0).max(0.0);
                            }
                            this.focus_block(bid, Some(win));
                            tcx.notify();
                        });
                    })
                    .child(
                        text(h.text.chars().take(20).collect::<String>())
                            .size(12.5)
                            .weight(if h.kind == BlockKind::Heading1 { 600 } else { 400 })
                            .color(if active {
                                theme.kit.accent
                            } else {
                                theme.kit.text_primary
                            }),
                    ),
            );
        }
    }
    panel
}

#[allow(clippy::too_many_arguments)]
fn render_document_canvas(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    dark: bool,
    title: &str,
    creator: &str,
    updated_at: &str,
    revision: u64,
    window: &Window,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let compact = profile.mode == LayoutMode::Compact;
    let pad_x = if compact { 14.0 } else { 40.0 };
    let sidebar_w = if profile.mode == LayoutMode::Expanded && !view.sidebar_collapsed {
        269.0
    } else {
        0.0
    };
    let outline_w = if !compact && view.doc_outline_open {
        221.0
    } else {
        0.0
    };
    let comments_w = if view.doc_comments_open { 301.0 } else { 0.0 };
    let canvas_w = (profile.viewport_width - sidebar_w - outline_w - comments_w).max(260.0);
    let page_max_w = 764.0_f32;
    let page_w = (canvas_w - pad_x * 2.0).clamp(240.0, page_max_w);
    let gutter_w = if compact { 0.0 } else { 44.0 };
    let content_w = (page_w - gutter_w).max(200.0);
    let dynamic_units = ((content_w - 20.0) / 8.0).floor().max(22.0) as usize;
    let wrap_units = if compact {
        dynamic_units.min(36)
    } else {
        dynamic_units.min(82)
    };

    let mut page = v_flex()
        .id("doc-page-column")
        .w_full()
        .max_w(page_max_w)
        .gap(6.0);

    // Optional Cover Banner
    if let Some(cover_idx) = view.doc_cover_idx {
        let preset = &COVER_PRESETS[cover_idx % COVER_PRESETS.len()];
        let e_chg = entity.clone();
        let e_rm = entity.clone();
        page = page.child(
            div().w_full().pb(12.0).child(
                h_flex()
                    .id("doc-cover-banner")
                    .w_full()
                    .h(132.0)
                    .px(18.0)
                    .py(14.0)
                    .rounded(10.0)
                    .bg(if dark { theme.callout_bg } else { preset.bg })
                    .items_end()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap(8.0)
                            .items_center()
                            .child(icons::doc_color(20.0))
                            .child(
                                text(preset.label)
                                    .size(12.0)
                                    .weight(600)
                                    .color(preset.accent),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(6.0)
                            .items_center()
                            .child(
                                Button::new("doc-cover-next", "更换封面")
                                    .secondary()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        e_chg.update(app, |this, tcx| {
                                            if !this.doc_locked {
                                                this.cycle_doc_cover();
                                                tcx.notify();
                                            }
                                        });
                                    }),
                            )
                            .child(
                                Button::new("doc-cover-rm", "移除")
                                    .ghost()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        e_rm.update(app, |this, tcx| {
                                            if !this.doc_locked {
                                                this.remove_doc_cover();
                                                tcx.notify();
                                            }
                                        });
                                    }),
                            ),
                    ),
            ),
        );
    }

    // Quick page actions strip above title (aligned to left text column after 44px gutter)
    let e_add_cover = entity.clone();
    let e_title_click = entity.clone();
    let e_title_key = entity.clone();
    let title_focused = window.is_focused(&view.doc_title_focus);

    let page_meta_controls = h_flex()
        .w_full()
        .pl(if compact { 0.0 } else { 44.0 })
        .pb(4.0)
        .gap(8.0)
        .items_center()
        .when(view.doc_cover_idx.is_none() && !view.doc_locked, |d| {
            d.child(
                h_flex()
                    .id("doc-inline-add-cover")
                    .h(24.0)
                    .px(7.0)
                    .gap(4.0)
                    .items_center()
                    .rounded(5.0)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e_add_cover.update(app, |this, tcx| {
                            if !this.doc_locked {
                                this.cycle_doc_cover();
                                tcx.notify();
                            }
                        });
                    })
                    .child(icons::image_cover(13.0, theme.kit.text_muted))
                    .child(
                        text("添加封面")
                            .size(11.5)
                            .color(theme.kit.text_muted),
                    ),
            )
        })
        .child(
            text(format!("v{revision}"))
                .size(11.5)
                .color(theme.kit.text_muted),
        );

    // Seamless borderless editable document title (30px bold)
    let title_size = if compact { 24.0 } else { 30.0 };
    let title_box = div()
        .id("doc-title-editable")
        .w_full()
        .pl(if compact { 0.0 } else { 44.0 })
        .py(4.0)
        .cursor(if view.doc_locked {
            CursorStyle::Default
        } else {
            CursorStyle::Text
        })
        .track_focus(&view.doc_title_focus)
        .when(!view.doc_locked, |d| {
            d.a11y_role(jian_ui::accesskit::Role::TextInput)
        })
        .on_click(move |_, win, app| {
            e_title_click.update(app, |this, tcx| {
                this.focus_title(win);
                tcx.notify();
            });
        })
        .on_key_down(move |ev, win, app| {
            e_title_key.update(app, |this, tcx| {
                if this.handle_title_key(
                    &ev.keystroke.key,
                    &ev.raw_key,
                    ev.keystroke.modifiers,
                    Some(win),
                    tcx,
                ) {
                    tcx.notify();
                    true
                } else {
                    false
                }
            })
        })
        .child(render_editable_text(
            title,
            view.doc_title_caret,
            title_focused && !view.doc_locked,
            "请输入标题",
            title_size,
            700,
            theme.kit.text_primary,
            theme.kit.text_muted,
            theme.kit.accent,
            if compact { 18 } else { 32 },
            content_w,
        ));

    // Author & edit timestamp line matching `apps/web/src/pages/doc-page.tsx`
    let author_line = h_flex()
        .w_full()
        .pl(if compact { 0.0 } else { 44.0 })
        .pt(2.0)
        .pb(14.0)
        .gap(8.0)
        .items_center()
        .child(
            Avatar::new(
                "doc-author-av",
                creator.chars().take(1).collect::<String>(),
                creator,
            )
            .size(20.0)
            .background(theme.kit.accent)
            .theme(theme.kit),
        )
        .child(
            text(format!(
                "{creator} · 最近修改于 {updated_at} · {} 个块",
                view.doc_blocks.len()
            ))
            .size(12.0)
            .color(theme.kit.text_muted),
        );

    page = page
        .child(page_meta_controls)
        .child(title_box)
        .child(author_line);
    if !compact {
        page = page.child(doc_extras::render_doc_reactions_bar(
            view,
            compact,
            theme,
            entity.clone(),
        ));
    }

    if view.doc_extras.watermark_enabled {
        page = page.child(doc_extras::render_doc_watermark_overlay(view, dark));
    }

    let remote_cursors = view.active_doc_remote_cursors();
    let find_match_blocks: HashSet<u64> = if view.doc_extras.find_bar_open
        && !view.doc_extras.find_query.is_empty()
    {
        view.compute_doc_find_matches()
            .into_iter()
            .map(|m| m.block_id)
            .collect()
    } else {
        HashSet::new()
    };

    // WYSIWYG Block List
    let mut blocks_col = v_flex().id("doc-blocks-stack").w_full().gap(4.0);
    let mut ordered_counter = 0usize;

    for (idx, block) in view.doc_blocks.iter().enumerate() {
        if block.kind == BlockKind::Ordered {
            ordered_counter += 1;
        } else {
            ordered_counter = 0;
        }
        let is_focused = window.is_focused(&block.focus_handle);
        let is_active = is_focused || view.active_block_id == Some(block.id);
        let is_sole_empty =
            view.doc_blocks.len() == 1 && block.kind == BlockKind::Paragraph && block.text.is_empty();
        let is_find_hit = find_match_blocks.contains(&block.id);

        blocks_col = blocks_col.child(render_block_row(
            view,
            block,
            idx,
            ordered_counter,
            is_focused,
            is_active,
            is_sole_empty,
            is_find_hit,
            &remote_cursors,
            compact,
            wrap_units,
            content_w,
            dark,
            theme,
            entity.clone(),
        ));
    }

    // Bottom click-to-type blank area
    let e_end_click = entity.clone();
    let end_spacer = div()
        .id("doc-end-whitespace")
        .w_full()
        .min_h(160.0)
        .cursor(if view.doc_locked {
            CursorStyle::Default
        } else {
            CursorStyle::Text
        })
        .on_click(move |_, win, app| {
            e_end_click.update(app, |this, tcx| {
                if !this.doc_locked {
                    this.focus_or_append_end_block(Some(win), tcx);
                    tcx.notify();
                }
            });
        });

    page = page.child(blocks_col);
    if compact {
        page = page.child(doc_extras::render_doc_reactions_bar(
            view,
            compact,
            theme,
            entity.clone(),
        ));
    }
    page = page.child(end_spacer);

    h_flex()
        .w_full()
        .px(pad_x)
        .pt(24.0)
        .pb(64.0)
        .justify_center()
        .child(page)
}

#[allow(clippy::too_many_arguments)]
fn render_block_row(
    view: &OpenLarkAppView,
    block: &DocBlock,
    idx: usize,
    ordered_num: usize,
    is_focused: bool,
    is_active: bool,
    is_sole_empty: bool,
    is_find_hit: bool,
    remote_cursors: &[RemoteDocCursor],
    compact: bool,
    wrap_units: usize,
    content_w: f32,
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let bid = block.id;
    let e_plus = entity.clone();
    let e_grip = entity.clone();
    let e_click = entity.clone();
    let e_key = entity.clone();
    let e_todo = entity.clone();

    let handle_color = if is_active {
        theme.kit.text_secondary
    } else {
        theme.kit.text_muted
    };

    let mut row = h_flex()
        .id(("doc-blk-row", idx))
        .w_full()
        .items_start()
        .gap(4.0);

    if !compact {
        row = row.child(
            h_flex()
                .w(40.0)
                .pt(match block.kind {
                    BlockKind::Heading1 => 14.0,
                    BlockKind::Heading2 => 10.0,
                    BlockKind::Heading3 => 6.0,
                    BlockKind::Callout => 12.0,
                    _ => 4.0,
                })
                .gap(2.0)
                .items_center()
                .opacity(if is_active { 1.0 } else { 0.35 })
                .hover(|s| s.opacity(1.0))
                .child(icons::icon_button(
                    ("blk-plus", idx),
                    icons::add(13.0, handle_color),
                    18.0,
                    theme.hover_bg,
                    move |_, win, app| {
                        e_plus.update(app, |this, tcx| {
                            if !this.doc_locked {
                                this.active_block_id = Some(bid);
                                this.block_menu_id = None;
                                this.slash_menu_block_id =
                                    if this.slash_menu_block_id == Some(bid) {
                                        None
                                    } else {
                                        Some(bid)
                                    };
                                this.slash_menu_index = 0;
                                if let Some(b) = this.doc_blocks.iter().find(|b| b.id == bid) {
                                    win.focus(&b.focus_handle);
                                }
                                tcx.notify();
                            }
                        });
                    },
                ))
                .child(icons::icon_button(
                    ("blk-grip", idx),
                    icons::grip_dots(13.0, handle_color),
                    18.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_grip.update(app, |this, tcx| {
                            if !this.doc_locked {
                                this.active_block_id = Some(bid);
                                this.slash_menu_block_id = None;
                                this.block_menu_id = if this.block_menu_id == Some(bid) {
                                    None
                                } else {
                                    Some(bid)
                                };
                                tcx.notify();
                            }
                        });
                    },
                )),
        );
    }

    let show_caret = is_focused && !view.doc_locked;
    let body_el = match block.kind {
        BlockKind::Heading1 => div().w_full().pt(14.0).pb(4.0).child(render_editable_text(
            &block.text,
            block.caret,
            show_caret,
            if is_active { "一级标题" } else { "" },
            24.0,
            700,
            theme.kit.text_primary,
            theme.kit.text_muted,
            theme.kit.accent,
            wrap_units.saturating_sub(14).max(18),
            content_w,
        )),
        BlockKind::Heading2 => div().w_full().pt(11.0).pb(3.0).child(render_editable_text(
            &block.text,
            block.caret,
            show_caret,
            if is_active { "二级标题" } else { "" },
            20.0,
            700,
            theme.kit.text_primary,
            theme.kit.text_muted,
            theme.kit.accent,
            wrap_units.saturating_sub(8).max(20),
            content_w,
        )),
        BlockKind::Heading3 => div().w_full().pt(7.0).pb(2.0).child(render_editable_text(
            &block.text,
            block.caret,
            show_caret,
            if is_active { "三级标题" } else { "" },
            16.5,
            600,
            theme.kit.text_primary,
            theme.kit.text_muted,
            theme.kit.accent,
            wrap_units.saturating_sub(4).max(22),
            content_w,
        )),
        BlockKind::Paragraph => div().w_full().py(3.0).child(render_editable_text(
            &block.text,
            block.caret,
            show_caret,
            if is_active || is_sole_empty {
                "输入正文，或输入 / 插入块"
            } else {
                ""
            },
            15.0,
            400,
            theme.kit.text_primary,
            theme.kit.text_muted,
            theme.kit.accent,
            wrap_units,
            content_w,
        )),
        BlockKind::Todo => h_flex()
            .w_full()
            .py(3.0)
            .gap(10.0)
            .items_start()
            .child(
                h_flex()
                    .id(("blk-todo-chk", idx))
                    .pt(2.5)
                    .cursor(if view.doc_locked {
                        CursorStyle::NotAllowed
                    } else {
                        CursorStyle::Pointer
                    })
                    .on_click(move |_, _, app| {
                        e_todo.update(app, |this, tcx| {
                            if !this.doc_locked {
                                this.toggle_block_todo(bid, tcx);
                                tcx.notify();
                            }
                        });
                    })
                    .child(icons::todo_box(
                        block.checked,
                        16.0,
                        theme.kit.accent,
                        theme.kit.border_strong,
                    )),
            )
            .child(div().flex_1().child(render_editable_text(
                &block.text,
                block.caret,
                show_caret,
                "待办事项",
                15.0,
                400,
                if block.checked {
                    theme.kit.text_muted
                } else {
                    theme.kit.text_primary
                },
                theme.kit.text_muted,
                theme.kit.accent,
                wrap_units.saturating_sub(4).max(20),
                (content_w - 26.0).max(160.0),
            ))),
        BlockKind::Bullet => h_flex()
            .w_full()
            .py(3.0)
            .gap(10.0)
            .items_start()
            .child(
                div().pt(8.5).pl(4.0).child(
                    div()
                        .w(5.0)
                        .h(5.0)
                        .rounded(999.0)
                        .bg(theme.kit.text_secondary),
                ),
            )
            .child(div().flex_1().child(render_editable_text(
                &block.text,
                block.caret,
                show_caret,
                "列表项",
                15.0,
                400,
                theme.kit.text_primary,
                theme.kit.text_muted,
                theme.kit.accent,
                wrap_units.saturating_sub(4).max(20),
                (content_w - 22.0).max(160.0),
            ))),
        BlockKind::Ordered => h_flex()
            .w_full()
            .py(3.0)
            .gap(8.0)
            .items_start()
            .child(
                div().min_w(20.0).pt(1.0).child(
                    text(format!("{ordered_num}."))
                        .size(14.5)
                        .weight(500)
                        .color(theme.kit.text_secondary),
                ),
            )
            .child(div().flex_1().child(render_editable_text(
                &block.text,
                block.caret,
                show_caret,
                "有序列表项",
                15.0,
                400,
                theme.kit.text_primary,
                theme.kit.text_muted,
                theme.kit.accent,
                wrap_units.saturating_sub(4).max(20),
                (content_w - 28.0).max(160.0),
            ))),
        BlockKind::Callout => {
            let pal = block.callout_tone.palette(dark);
            h_flex()
                .w_full()
                .my(4.0)
                .px(14.0)
                .py(11.0)
                .gap(10.0)
                .items_start()
                .rounded(8.0)
                .bg(pal.bg)
                .border_1()
                .border_color(if is_active { pal.accent } else { pal.border })
                .child(div().pt(2.0).child(icons::callout(16.0, pal.accent)))
                .child(div().flex_1().child(render_editable_text(
                    &block.text,
                    block.caret,
                    show_caret,
                    "输入高亮提示内容",
                    14.0,
                    400,
                    theme.kit.text_primary,
                    theme.kit.text_muted,
                    pal.accent,
                    wrap_units.saturating_sub(6).max(20),
                    (content_w - 56.0).max(160.0),
                )))
        }
        BlockKind::Quote => h_flex()
            .w_full()
            .my(4.0)
            .py(2.0)
            .gap(12.0)
            .items_stretch()
            .child(div().w(3.0).rounded(2.0).bg(theme.kit.border_strong))
            .child(div().flex_1().child(render_editable_text(
                &block.text,
                block.caret,
                show_caret,
                "输入引用文本",
                14.5,
                400,
                theme.kit.text_secondary,
                theme.kit.text_muted,
                theme.kit.accent,
                wrap_units.saturating_sub(4).max(20),
                (content_w - 18.0).max(160.0),
            ))),
        BlockKind::Code => {
            let lang = if block.code_lang.is_empty() {
                "text"
            } else {
                block.code_lang.as_str()
            };
            v_flex()
                .w_full()
                .my(4.0)
                .px(14.0)
                .py(10.0)
                .gap(6.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(if is_active {
                    theme.kit.accent
                } else {
                    theme.kit.border
                })
                .child(
                    text(lang.to_string())
                        .size(11.0)
                        .weight(600)
                        .color(theme.kit.text_muted),
                )
                .child(render_editable_text_inner(
                    &block.text,
                    block.caret,
                    show_caret,
                    "// 输入代码…",
                    13.0,
                    400,
                    theme.kit.text_primary,
                    theme.kit.text_muted,
                    theme.kit.accent,
                    wrap_units.saturating_sub(4).max(20),
                    (content_w - 30.0).max(160.0),
                    false,
                ))
        }
        BlockKind::Divider => h_flex()
            .w_full()
            .h(22.0)
            .items_center()
            .child(
                div()
                    .w_full()
                    .h(if is_active { 2.0 } else { 1.0 })
                    .bg(if is_active {
                        theme.kit.accent
                    } else {
                        theme.kit.border
                    }),
            ),
        kind if kind.is_rich() => doc_extras::render_rich_block(
            view,
            block,
            idx,
            is_active,
            dark,
            theme,
            entity.clone(),
        ),
        _ => div(),
    };

    let mut surface_content = v_flex().w_full();
    if let Some(cursors_bar) = doc_extras::render_block_remote_cursors(remote_cursors, idx, theme) {
        surface_content = surface_content.child(cursors_bar);
    }
    surface_content = surface_content.child(body_el);

    let block_surface = div()
        .id(("doc-blk-body", idx))
        .w_full()
        .rounded(4.0)
        .when(is_find_hit, |d| {
            d.bg(Color::rgba_u8(255, 200, 50, 0.22))
                .border_1()
                .border_color(Color::rgb_u8(255, 160, 0))
                .px(4.0)
        })
        .cursor(if view.doc_locked {
            CursorStyle::Default
        } else if block.kind == BlockKind::Divider {
            CursorStyle::Pointer
        } else {
            CursorStyle::Text
        })
        .track_focus(&block.focus_handle)
        .when(!view.doc_locked && block.kind != BlockKind::Divider, |d| {
            d.a11y_role(jian_ui::accesskit::Role::MultilineTextInput)
        })
        .on_click(move |_, win, app| {
            e_click.update(app, |this, tcx| {
                this.focus_block(bid, Some(win));
                tcx.notify();
            });
        })
        .on_key_down(move |ev, win, app| {
            e_key.update(app, |this, tcx| {
                if this.handle_block_key(
                    bid,
                    &ev.keystroke.key,
                    &ev.raw_key,
                    ev.keystroke.modifiers,
                    Some(win),
                    tcx,
                ) {
                    tcx.notify();
                    true
                } else {
                    false
                }
            })
        })
        .child(surface_content);

    let mut block_col = v_flex().flex_1().min_w(0.0).child(block_surface);
    if let Some(sug_bar) =
        doc_extras::render_block_inline_suggestions(view, bid, theme, entity.clone())
    {
        block_col = block_col.child(sug_bar);
    }

    row.child(block_col)
}

#[allow(clippy::too_many_arguments)]
fn compute_popover_bounds(
    window: &Window,
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    block_idx: usize,
    menu_w: f32,
    menu_h: f32,
    x_offset_desktop: f32,
) -> Rect {
    let (win_w, win_h) = window.viewport_size();
    let viewport_w = if win_w > 0.0 {
        win_w
    } else {
        profile.viewport_width.max(320.0)
    };
    let viewport_h = if win_h > 0.0 {
        win_h
    } else {
        profile.viewport_height.max(320.0)
    };
    let compact = profile.mode == LayoutMode::Compact;

    let row_bounds = window
        .element_bounds(&ElementId::from(("doc-blk-row", block_idx)))
        .unwrap_or_else(|| {
            let sidebar_w = if profile.mode == LayoutMode::Expanded && !view.sidebar_collapsed {
                240.0
            } else {
                0.0
            };
            let outline_w = if !compact && view.doc_outline_open {
                221.0
            } else {
                0.0
            };
            let comments_w = if view.doc_comments_open { 301.0 } else { 0.0 };
            let pad_x = if compact { 14.0 } else { 40.0 };
            let canvas_w = (viewport_w - sidebar_w - outline_w - comments_w).max(260.0);
            let page_w = (canvas_w - pad_x * 2.0).clamp(240.0, 764.0);
            let page_left = sidebar_w + outline_w + ((canvas_w - page_w) * 0.5).max(pad_x);

            let top_chrome = if compact { 96.0 } else { 90.0 };
            let cover_h = if view.doc_cover_idx.is_some() {
                144.0
            } else {
                0.0
            };
            let header_h = 140.0;
            let preceding_h: f32 = view
                .doc_blocks
                .iter()
                .take(block_idx)
                .map(|b| match b.kind {
                    BlockKind::Callout => 58.0,
                    BlockKind::Heading1 => 48.0,
                    BlockKind::Heading2 => 42.0,
                    BlockKind::Heading3 => 36.0,
                    BlockKind::Code => 72.0,
                    _ => 32.0,
                })
                .sum();
            let cur_row_h = view
                .doc_blocks
                .get(block_idx)
                .map(|b| match b.kind {
                    BlockKind::Callout => 54.0,
                    BlockKind::Heading1 => 44.0,
                    BlockKind::Heading2 => 38.0,
                    BlockKind::Heading3 => 32.0,
                    BlockKind::Code => 68.0,
                    _ => 30.0,
                })
                .unwrap_or(30.0);
            let est_row_y =
                top_chrome + 24.0 + cover_h + header_h + preceding_h - view.main_scroll_y;
            Rect::xywh(page_left, est_row_y, page_w, cur_row_h)
        });

    let raw_x = row_bounds.origin.x + if compact { 0.0 } else { x_offset_desktop };
    let clamped_x = raw_x.clamp(12.0, (viewport_w - menu_w - 12.0).max(12.0));

    let below_y = row_bounds.origin.y + row_bounds.size.y + 6.0;
    let above_y = row_bounds.origin.y - menu_h - 6.0;
    let desired_y = if row_bounds.origin.y + row_bounds.size.y + menu_h + 12.0 > viewport_h {
        above_y
    } else {
        below_y
    };

    let min_y = 104.0_f32.min((viewport_h - menu_h - 12.0).max(12.0));
    let max_y = (viewport_h - menu_h - 12.0).max(min_y);
    let clamped_y = desired_y.clamp(min_y, max_y);

    Rect::xywh(clamped_x, clamped_y, menu_w, menu_h)
}

#[allow(clippy::too_many_arguments)]
fn render_slash_menu_portal(
    view: &OpenLarkAppView,
    block: &DocBlock,
    block_idx: usize,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    window: &Window,
    entity: Entity<OpenLarkAppView>,
) -> Deferred {
    let query = block.slash_query().unwrap_or("");
    let items = all_slash_menu_items(query);
    let bid = block.id;
    let menu_w = 256.0_f32;

    let mut group_count = 0usize;
    let mut prev_group = "";
    for item in &items {
        if item.group != prev_group {
            prev_group = item.group;
            group_count += 1;
        }
    }

    let menu_h = if items.is_empty() {
        48.0
    } else {
        // py(5)*2 + border(2) + groups*18 + items*28 + small cushion, capped for viewport
        (12.0 + (group_count as f32) * 18.0 + (items.len() as f32) * 28.0 + 4.0).min(460.0)
    };

    let mut menu = v_flex()
        .id("doc-slash-menu")
        .w(menu_w)
        .py(5.0)
        .px(6.0)
        .rounded(8.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .shadow_md()
        .block_mouse();

    if items.is_empty() {
        menu = menu.child(
            div()
                .px(10.0)
                .py(8.0)
                .child(text("无匹配的块类型").size(12.5).color(theme.kit.text_muted)),
        );
    } else {
        let active_idx = view.slash_menu_index.min(items.len().saturating_sub(1));
        let mut last_group = "";
        for (idx, item) in items.iter().enumerate() {
            if item.group != last_group {
                last_group = item.group;
                menu = menu.child(
                    h_flex().w_full().h(18.0).px(8.0).items_center().child(
                        text(item.group)
                            .size(11.0)
                            .weight(500)
                            .color(theme.kit.text_muted),
                    ),
                );
            }
            let selected = idx == active_idx;
            let kind = item.kind;
            let e_pick = entity.clone();
            menu = menu.child(
                h_flex()
                    .id(("slash-item", idx))
                    .w_full()
                    .h(28.0)
                    .px(8.0)
                    .justify_between()
                    .items_center()
                    .rounded(6.0)
                    .cursor_pointer()
                    .when(selected, |d| d.bg(theme.active_bg))
                    .when(!selected, |d| d.hover(|s| s.bg(theme.hover_bg)))
                    .on_click(move |_, win, app| {
                        e_pick.update(app, |this, tcx| {
                            this.apply_rich_slash_command(bid, kind, Some(win), tcx);
                            tcx.notify();
                        });
                    })
                    .child(
                        h_flex()
                            .gap(8.0)
                            .items_center()
                            .child(block_kind_icon(
                                kind,
                                14.0,
                                if selected {
                                    theme.kit.accent
                                } else {
                                    theme.kit.text_secondary
                                },
                                theme,
                            ))
                            .child(
                                text(item.label)
                                    .size(13.0)
                                    .weight(if selected { 600 } else { 400 })
                                    .color(if selected {
                                        theme.kit.accent
                                    } else {
                                        theme.kit.text_primary
                                    }),
                            ),
                    )
                    .when(!item.shortcut.is_empty(), |d| {
                        d.child(
                            text(item.shortcut)
                                .size(11.0)
                                .color(theme.kit.text_muted),
                        )
                    }),
            );
        }
    }

    let bounds = compute_popover_bounds(window, view, profile, block_idx, menu_w, menu_h, 44.0);
    deferred(menu).with_priority(30).with_bounds(bounds)
}

#[allow(clippy::too_many_arguments)]
fn render_block_action_menu_portal(
    view: &OpenLarkAppView,
    block_id: u64,
    block_idx: usize,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    window: &Window,
    entity: Entity<OpenLarkAppView>,
) -> Deferred {
    let e_up = entity.clone();
    let e_dn = entity.clone();
    let e_dup = entity.clone();
    let e_del = entity.clone();

    let current_kind = view
        .doc_blocks
        .iter()
        .find(|b| b.id == block_id)
        .map(|b| b.kind);
    let can_move_up = block_idx > 0;
    let can_move_dn = block_idx + 1 < view.doc_blocks.len();

    let convert_rows: [&[BlockKind]; 3] = [
        &[
            BlockKind::Paragraph,
            BlockKind::Heading1,
            BlockKind::Heading2,
            BlockKind::Heading3,
        ],
        &[
            BlockKind::Todo,
            BlockKind::Bullet,
            BlockKind::Ordered,
            BlockKind::Callout,
        ],
        &[BlockKind::Quote, BlockKind::Code, BlockKind::Divider],
    ];

    let mut conv_col = v_flex().w_full().gap(4.0).pb(2.0);
    for (ri, row_kinds) in convert_rows.iter().enumerate() {
        let mut r = h_flex().w_full().gap(4.0);
        for (ci, k) in row_kinds.iter().enumerate() {
            let kind = *k;
            let is_cur = current_kind == Some(kind);
            let idx = ri * 4 + ci;
            let e_c = entity.clone();
            r = r.child(
                h_flex()
                    .id(("blk-conv", idx))
                    .flex_1()
                    .h(24.0)
                    .items_center()
                    .justify_center()
                    .rounded(5.0)
                    .bg(if is_cur {
                        theme.active_bg
                    } else {
                        theme.sidebar_bg
                    })
                    .border_1()
                    .border_color(if is_cur {
                        theme.kit.accent
                    } else {
                        theme.kit.border
                    })
                    .cursor_pointer()
                    .when(!is_cur, |d| d.hover(|s| s.bg(theme.hover_bg)))
                    .on_click(move |_, win, app| {
                        e_c.update(app, |this, tcx| {
                            this.convert_block_kind(block_id, kind, Some(win), tcx);
                            tcx.notify();
                        });
                    })
                    .child(
                        text(kind.short_label())
                            .size(11.5)
                            .weight(if is_cur { 600 } else { 500 })
                            .color(if is_cur {
                                theme.kit.accent
                            } else {
                                theme.kit.text_primary
                            }),
                    ),
            );
        }
        conv_col = conv_col.child(r);
    }

    let menu_w = 236.0_f32;
    let menu_h = 252.0_f32;

    let card = v_flex()
        .id("doc-block-menu")
        .w(menu_w)
        .p(8.0)
        .gap(4.0)
        .rounded(8.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .shadow_md()
        .block_mouse()
        .child(
            text("转换为")
                .size(11.0)
                .weight(500)
                .color(theme.kit.text_muted),
        )
        .child(conv_col)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            h_flex()
                .id("blk-act-up")
                .w_full()
                .h(28.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .rounded(5.0)
                .opacity(if can_move_up { 1.0 } else { 0.4 })
                .cursor(if can_move_up {
                    CursorStyle::Pointer
                } else {
                    CursorStyle::NotAllowed
                })
                .when(can_move_up, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_up.update(app, |this, tcx| {
                        if can_move_up {
                            this.move_block(block_id, -1, tcx);
                            tcx.notify();
                        }
                    });
                })
                .child(icons::arrow_up(14.0, theme.kit.text_secondary))
                .child(text("上移一段").size(12.5).color(theme.kit.text_primary)),
        )
        .child(
            h_flex()
                .id("blk-act-dn")
                .w_full()
                .h(28.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .rounded(5.0)
                .opacity(if can_move_dn { 1.0 } else { 0.4 })
                .cursor(if can_move_dn {
                    CursorStyle::Pointer
                } else {
                    CursorStyle::NotAllowed
                })
                .when(can_move_dn, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_dn.update(app, |this, tcx| {
                        if can_move_dn {
                            this.move_block(block_id, 1, tcx);
                            tcx.notify();
                        }
                    });
                })
                .child(icons::arrow_down(14.0, theme.kit.text_secondary))
                .child(text("下移一段").size(12.5).color(theme.kit.text_primary)),
        )
        .child(
            h_flex()
                .id("blk-act-dup")
                .w_full()
                .h(28.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .rounded(5.0)
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    e_dup.update(app, |this, tcx| {
                        this.duplicate_block(block_id, tcx);
                        tcx.notify();
                    });
                })
                .child(icons::copy(14.0, theme.kit.text_secondary))
                .child(text("复制块").size(12.5).color(theme.kit.text_primary)),
        )
        .child(
            h_flex()
                .id("blk-act-del")
                .w_full()
                .h(28.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .rounded(5.0)
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    e_del.update(app, |this, tcx| {
                        this.delete_block(block_id, tcx);
                        tcx.notify();
                    });
                })
                .child(icons::trash(14.0, theme.kit.destructive))
                .child(text("删除块").size(12.5).color(theme.kit.destructive)),
        );

    let bounds = compute_popover_bounds(window, view, profile, block_idx, menu_w, menu_h, 22.0);
    deferred(card).with_priority(30).with_bounds(bounds)
}

fn render_comments_pane(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    comments: &[openlark_core::model::DocComment],
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_close = entity.clone();
    let e_send = entity.clone();
    let e_enter = entity.clone();
    let cmt_state = view.doc_comment_input.clone();
    let cmt_state_enter = view.doc_comment_input.clone();

    let panel = v_flex()
        .id("doc-comments-pane")
        .w(300.0)
        .h_full()
        .p(14.0)
        .gap(10.0)
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(format!("文档评论 ({})", comments.len()))
                        .size(14.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(icons::icon_button(
                    "doc-cmt-close",
                    icons::close(14.0, theme.kit.text_muted),
                    24.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_close.update(app, |this, tcx| {
                            this.doc_comments_open = false;
                            tcx.notify();
                        });
                    },
                )),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    let mut list = v_flex().w_full().flex_1().gap(8.0).overflow_hidden();
    if comments.is_empty() {
        list = list.child(
            text("暂无评论，在下方输入内容开始讨论")
                .size(12.5)
                .color(theme.kit.text_muted),
        );
    } else {
        for (i, c) in comments.iter().enumerate() {
            list = list.child(
                v_flex()
                    .id(("doc-c", i))
                    .w_full()
                    .p(10.0)
                    .gap(4.0)
                    .bg(theme.sidebar_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .rounded(8.0)
                    .child(
                        text(format!("{} · {}", c.author_name, c.created_at))
                            .size(11.5)
                            .weight(600)
                            .color(theme.kit.accent),
                    )
                    .child(wrapped_text(&c.body, 30, 12.5, theme.kit.text_primary, 400)),
            );
        }
    }

    panel.child(list).child(
        h_flex()
            .w_full()
            .gap(6.0)
            .items_center()
            .child(
                div()
                    .flex_1()
                    .on_key_down(move |ev, _, app| {
                        if ev.keystroke.key == "enter" {
                            let body = cmt_state_enter.read(app).value().to_string();
                            e_enter.update(app, |this, tcx| {
                                this.add_doc_comment(&body, tcx);
                                tcx.notify();
                            });
                            true
                        } else {
                            false
                        }
                    })
                    .child(Input::new("doc-cmt-input", cmt_state.clone()).theme(theme.kit)),
            )
            .child(
                Button::new("doc-cmt-send", "发送")
                    .primary()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        let body = cmt_state.read(app).value().to_string();
                        e_send.update(app, |this, tcx| {
                            this.add_doc_comment(&body, tcx);
                            tcx.notify();
                        });
                    }),
            ),
    )
}

fn block_kind_icon(
    kind: BlockKind,
    size: f32,
    color: Color,
    theme: OpenLarkTheme,
) -> AnyElement {
    match kind {
        BlockKind::Paragraph => icons::edit(size, color).into_any_element(),
        BlockKind::Heading1 => text("H1")
            .size((size * 0.78).max(10.0))
            .weight(700)
            .color(color)
            .into_any_element(),
        BlockKind::Heading2 => text("H2")
            .size((size * 0.78).max(10.0))
            .weight(700)
            .color(color)
            .into_any_element(),
        BlockKind::Heading3 => text("H3")
            .size((size * 0.78).max(10.0))
            .weight(700)
            .color(color)
            .into_any_element(),
        BlockKind::Todo => icons::todo_box(false, size, theme.kit.accent, color).into_any_element(),
        BlockKind::Bullet => icons::bullet_list(size, color).into_any_element(),
        BlockKind::Ordered => icons::ordered_list(size, color).into_any_element(),
        BlockKind::Callout => icons::callout(size, color).into_any_element(),
        BlockKind::Quote => icons::quote(size, color).into_any_element(),
        BlockKind::Code => icons::code(size, color).into_any_element(),
        BlockKind::Divider => icons::divider(size, color).into_any_element(),
        BlockKind::CollabTable => icons::grid_view(size, color).into_any_element(),
        BlockKind::Columns => icons::list_view(size, color).into_any_element(),
        BlockKind::Math => text("∑")
            .size((size * 0.92).max(11.0))
            .weight(700)
            .color(color)
            .into_any_element(),
        BlockKind::Mermaid => icons::whiteboard_color(size).into_any_element(),
        BlockKind::Image => icons::image_cover(size, color).into_any_element(),
        BlockKind::Audio => icons::play(size, color).into_any_element(),
        BlockKind::Video => icons::play(size, theme.kit.accent).into_any_element(),
        BlockKind::FileAttachment => icons::doc_color(size).into_any_element(),
        BlockKind::Poll => icons::check(size, color).into_any_element(),
        BlockKind::Countdown => icons::clock(size, color).into_any_element(),
        BlockKind::Tabs => icons::grid_view(size, color).into_any_element(),
        BlockKind::SyncedBlock => icons::copy(size, theme.kit.destructive).into_any_element(),
        BlockKind::LinkPreview => icons::link(size, color).into_any_element(),
        BlockKind::SubpageToc => icons::outline(size, color).into_any_element(),
        BlockKind::OpenPencil => icons::design_color(size).into_any_element(),
    }
}

/// Split `raw` into byte ranges `(start, end)` per visual wrapped line while preserving
/// exact UTF-8 byte offsets and preferring ASCII word boundaries.
fn wrap_byte_ranges(raw: &str, max_units: usize) -> Vec<(usize, usize)> {
    let limit = max_units.max(8);
    let mut ranges = Vec::new();
    let mut line_start = 0usize;

    for raw_line in raw.split('\n') {
        let abs_line_end = line_start + raw_line.len();
        if raw_line.is_empty() {
            ranges.push((line_start, line_start));
        } else {
            let mut seg_start = line_start;
            let mut width = 0usize;
            let mut last_space_after: Option<(usize, usize)> = None;
            let chars: Vec<(usize, char)> = raw_line.char_indices().collect();
            let mut ci = 0usize;
            while ci < chars.len() {
                let (rel_idx, ch) = chars[ci];
                let abs_idx = line_start + rel_idx;
                let w = if ch.is_ascii() { 1 } else { 2 };
                if width + w > limit && abs_idx > seg_start {
                    if let Some((break_pos, _)) = last_space_after {
                        if break_pos > seg_start {
                            ranges.push((seg_start, break_pos));
                            seg_start = break_pos;
                            width = raw[seg_start..abs_idx]
                                .chars()
                                .map(|c| if c.is_ascii() { 1 } else { 2 })
                                .sum();
                            last_space_after = None;
                            continue;
                        }
                    }
                    ranges.push((seg_start, abs_idx));
                    seg_start = abs_idx;
                    width = 0;
                    last_space_after = None;
                }
                width += w;
                if ch == ' ' || !ch.is_ascii() {
                    let after = abs_idx + ch.len_utf8();
                    last_space_after = Some((after, width));
                }
                ci += 1;
            }
            ranges.push((seg_start, abs_line_end));
        }
        line_start = abs_line_end + 1; // skip '\n'
    }

    if ranges.is_empty() {
        ranges.push((0, 0));
    }
    ranges
}

#[derive(Debug, Clone)]
enum RichSpan {
    Plain(String),
    Bold(String),
    Code { text: String, bold: bool },
}

/// Proportional character advance width estimate (in logical pixels) matching system sans-serif
/// so sibling inline spans do not inherit `TextElement::estimate_size()`'s inflated ASCII `0.56` width.
fn measure_char_px(ch: char, font_size: f32, bold: bool) -> f32 {
    if !ch.is_ascii() {
        return match ch {
            '\u{00B7}' | '\u{2022}' => font_size * 0.42,
            _ => font_size * 1.0,
        };
    }
    let ratio = match ch {
        ' ' => 0.28,
        'i' | 'l' | 'I' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' | '`' => 0.28,
        't' | 'f' | 'j' | 'r' | '(' | ')' | '[' | ']' | '{' | '}' | '/' | '\\' | '-' => 0.37,
        'm' | 'w' => 0.79,
        'M' | 'W' => 0.90,
        'A'..='Z' => 0.69,
        'a'..='z' | '0'..='9' => 0.53,
        '+' | '=' | '<' | '>' | '~' | '%' | '@' | '&' => 0.60,
        _ => 0.50,
    };
    let bold_scale = if bold { 1.05 } else { 1.0 };
    font_size * ratio * bold_scale
}

fn measure_text_px(s: &str, font_size: f32, bold: bool) -> f32 {
    s.chars().map(|c| measure_char_px(c, font_size, bold)).sum()
}

/// Expand `jian_kit::parse_inline_spans` while also recognizing nested `` `code` `` inside `**bold**`.
fn parse_rich_spans(raw: &str) -> Vec<RichSpan> {
    let mut out = Vec::new();
    for span in parse_inline_spans(raw) {
        match span {
            InlineSpan::Plain(s) => {
                if !s.is_empty() {
                    out.push(RichSpan::Plain(s));
                }
            }
            InlineSpan::Code(s) => {
                if !s.is_empty() {
                    out.push(RichSpan::Code {
                        text: s,
                        bold: false,
                    });
                }
            }
            InlineSpan::Bold(s) => {
                if s.contains('`') {
                    let mut rest = s.as_str();
                    while let Some(open) = rest.find('`') {
                        let before = &rest[..open];
                        let after_open = &rest[open + 1..];
                        if let Some(close) = after_open.find('`') {
                            if !before.is_empty() {
                                out.push(RichSpan::Bold(before.to_string()));
                            }
                            let code = &after_open[..close];
                            if !code.is_empty() {
                                out.push(RichSpan::Code {
                                    text: code.to_string(),
                                    bold: true,
                                });
                            }
                            rest = &after_open[close + 1..];
                        } else {
                            break;
                        }
                    }
                    if !rest.is_empty() {
                        out.push(RichSpan::Bold(rest.to_string()));
                    }
                } else if !s.is_empty() {
                    out.push(RichSpan::Bold(s));
                }
            }
        }
    }
    out
}

fn wrap_rich_spans_to_lines(
    spans: Vec<RichSpan>,
    font_size: f32,
    max_line_px: f32,
) -> Vec<Vec<RichSpan>> {
    let limit = max_line_px.max(120.0);
    let code_size = (font_size - 1.0).max(11.0);
    let mut lines: Vec<Vec<RichSpan>> = Vec::new();
    let mut cur_line: Vec<RichSpan> = Vec::new();
    let mut cur_x = 0.0_f32;

    for span in spans {
        match span {
            RichSpan::Code { text, bold } => {
                let chip_w = measure_text_px(&text, code_size, bold) + 12.0;
                if !cur_line.is_empty() && cur_x + chip_w > limit {
                    lines.push(std::mem::take(&mut cur_line));
                    cur_x = 0.0;
                }
                cur_line.push(RichSpan::Code { text, bold });
                cur_x += chip_w;
            }
            RichSpan::Plain(ref s) | RichSpan::Bold(ref s) => {
                let is_bold = matches!(span, RichSpan::Bold(_));
                let mut rest = s.as_str();
                while !rest.is_empty() {
                    if cur_line.is_empty() {
                        rest = rest.trim_start_matches(' ');
                        if rest.is_empty() {
                            break;
                        }
                    }
                    let mut seg_end = 0usize;
                    let mut seg_w = 0.0_f32;
                    let mut last_break: Option<(usize, f32)> = None;
                    let mut overflowed = false;

                    for (byte_idx, ch) in rest.char_indices() {
                        let cw = measure_char_px(ch, font_size, is_bold);
                        if cur_x + seg_w + cw > limit && (seg_end > 0 || !cur_line.is_empty()) {
                            overflowed = true;
                            break;
                        }
                        seg_w += cw;
                        seg_end = byte_idx + ch.len_utf8();
                        if ch == ' ' || !ch.is_ascii() {
                            last_break = Some((seg_end, seg_w));
                        }
                    }

                    if !overflowed {
                        let piece = &rest[..seg_end];
                        if !piece.is_empty() {
                            cur_line.push(if is_bold {
                                RichSpan::Bold(piece.to_string())
                            } else {
                                RichSpan::Plain(piece.to_string())
                            });
                            cur_x += seg_w;
                        }
                        break;
                    }

                    if seg_end == 0 && !cur_line.is_empty() {
                        lines.push(std::mem::take(&mut cur_line));
                        cur_x = 0.0;
                        continue;
                    }

                    let cut = if let Some((b_idx, _)) = last_break {
                        if b_idx > 0 {
                            b_idx
                        } else {
                            seg_end
                        }
                    } else if seg_end > 0 {
                        seg_end
                    } else {
                        rest.chars().next().map_or(rest.len(), char::len_utf8)
                    };

                    let piece = rest[..cut].trim_end_matches(' ');
                    if !piece.is_empty() {
                        cur_line.push(if is_bold {
                            RichSpan::Bold(piece.to_string())
                        } else {
                            RichSpan::Plain(piece.to_string())
                        });
                    }
                    lines.push(std::mem::take(&mut cur_line));
                    cur_x = 0.0;
                    rest = &rest[cut..];
                }
            }
        }
    }

    if !cur_line.is_empty() || lines.is_empty() {
        lines.push(cur_line);
    }
    lines
}

#[allow(clippy::too_many_arguments)]
fn render_rich_unfocused_lines(
    raw: &str,
    font_size: f32,
    weight: u16,
    color: Color,
    accent_color: Color,
    max_line_px: f32,
) -> Option<Div> {
    if !(raw.contains("**") || raw.contains('`')) {
        return None;
    }
    let code_size = (font_size - 1.0).max(11.0);
    let mut col = v_flex().w_full().gap(4.0);
    for para in raw.split('\n') {
        let parsed = parse_rich_spans(para);
        for line_spans in wrap_rich_spans_to_lines(parsed, font_size, max_line_px) {
            let mut row = h_flex().w_full().items_center();
            for span in line_spans {
                match span {
                    RichSpan::Plain(s) => {
                        if !s.is_empty() {
                            let w = measure_text_px(&s, font_size, weight >= 600).ceil();
                            row = row.child(
                                div()
                                    .w(w)
                                    .min_w(0.0)
                                    .max_w(w)
                                    .flex_shrink_0()
                                    .child(text(s).size(font_size).weight(weight).color(color)),
                            );
                        }
                    }
                    RichSpan::Bold(s) => {
                        if !s.is_empty() {
                            let w = measure_text_px(&s, font_size, true).ceil();
                            row = row.child(
                                div()
                                    .w(w)
                                    .min_w(0.0)
                                    .max_w(w)
                                    .flex_shrink_0()
                                    .child(text(s).size(font_size).weight(700).color(color)),
                            );
                        }
                    }
                    RichSpan::Code { text: s, bold } => {
                        let inner_w = measure_text_px(&s, code_size, bold).ceil();
                        row = row.child(
                            div()
                                .mx(2.0)
                                .px(4.0)
                                .py(1.0)
                                .flex_shrink_0()
                                .rounded(4.0)
                                .bg(Color::rgba_u8(20, 86, 240, 0.08))
                                .child(
                                    div()
                                        .w(inner_w)
                                        .min_w(0.0)
                                        .max_w(inner_w)
                                        .flex_shrink_0()
                                        .child(
                                            text(s)
                                                .size(code_size)
                                                .weight(if bold { 600 } else { 500 })
                                                .color(accent_color),
                                        ),
                                ),
                        );
                    }
                }
            }
            col = col.child(row);
        }
    }
    Some(col)
}

#[allow(clippy::too_many_arguments)]
fn render_editable_text(
    raw: &str,
    caret: usize,
    focused: bool,
    placeholder: &str,
    font_size: f32,
    weight: u16,
    color: Color,
    muted_color: Color,
    caret_color: Color,
    wrap_units: usize,
    max_line_px: f32,
) -> Div {
    render_editable_text_inner(
        raw,
        caret,
        focused,
        placeholder,
        font_size,
        weight,
        color,
        muted_color,
        caret_color,
        wrap_units,
        max_line_px,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_editable_text_inner(
    raw: &str,
    caret: usize,
    focused: bool,
    placeholder: &str,
    font_size: f32,
    weight: u16,
    color: Color,
    muted_color: Color,
    caret_color: Color,
    wrap_units: usize,
    max_line_px: f32,
    allow_rich_markdown: bool,
) -> Div {
    if allow_rich_markdown && !focused && !raw.is_empty() {
        if let Some(rich) = render_rich_unfocused_lines(
            raw,
            font_size,
            weight,
            color,
            caret_color,
            (max_line_px - 10.0).max(140.0),
        ) {
            return rich;
        }
    }
    let mut col = v_flex().w_full().gap(4.0);

    if raw.is_empty() {
        return col.child(
            CaretTextLine::new("")
                .caret(if focused { Some(0) } else { None })
                .placeholder(placeholder)
                .size(font_size)
                .weight(weight)
                .color(color)
                .placeholder_color(muted_color)
                .caret_color(caret_color),
        );
    }

    let mut safe_caret = caret.min(raw.len());
    while safe_caret > 0 && !raw.is_char_boundary(safe_caret) {
        safe_caret -= 1;
    }

    let ranges = wrap_byte_ranges(raw, wrap_units);
    let mut caret_drawn = false;

    for &(start, end) in ranges.iter() {
        let has_caret = focused && !caret_drawn && safe_caret >= start && safe_caret <= end;
        let line_caret = if has_caret {
            caret_drawn = true;
            Some(safe_caret.saturating_sub(start))
        } else {
            None
        };
        let slice = &raw[start..end];
        col = col.child(
            CaretTextLine::new(slice)
                .caret(line_caret)
                .size(font_size)
                .weight(weight)
                .color(color)
                .placeholder_color(muted_color)
                .caret_color(caret_color),
        );
    }

    col
}
