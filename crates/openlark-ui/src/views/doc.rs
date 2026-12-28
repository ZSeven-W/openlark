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

/// The page scrolls directly below the shell header. Block controls live in its gutter.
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
    let creator = meta.map(|m| m.creator_name.as_str()).unwrap_or(&view.snapshot.user.name);
    let updated_at = meta.map(|m| m.updated_at.as_str()).unwrap_or("刚刚");
    let comments = content.map(|c| c.comments.clone()).unwrap_or_default();
    let dark = matches!(
        theme.kit.mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    );

    let has_panel =
        view.doc_comments_open || view.doc_extras.active_panel != doc_extras::DocSidePanel::None;
    let overlay_panel = use_panel_sheet(view, profile);
    let mut workspace_row = h_flex().w_full().flex_1().min_h(0.0).overflow_hidden();

    // Optional left Document Outline panel
    if outline_visible(view, profile) {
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

    let mut root = v_flex().id("doc-view").size_full().bg(theme.canvas_bg);
    if has_panel {
        let pane = if view.doc_comments_open {
            Some(render_comments_pane(view, theme, &comments, entity.clone()))
        } else {
            doc_extras::render_doc_extra_side_panel(view, theme, entity.clone())
        };
        if let Some(pane) = pane {
            if overlay_panel {
                let e = entity.clone();
                root = root.child(
                    Sheet::new("doc-panel-sheet", true, "")
                        .side(SheetSide::Right)
                        .extent(340.0_f32.min(profile.viewport_width))
                        .theme(theme.kit)
                        .content(pane)
                        .on_dismiss(move |_, app| {
                            e.update(app, |v, cx| {
                                v.doc_comments_open = false;
                                v.doc_extras.active_panel = doc_extras::DocSidePanel::None;
                                cx.notify();
                            });
                        }),
                );
            } else {
                workspace_row = workspace_row
                    .child(div().w(1.0).h_full().bg(theme.kit.border))
                    .child(pane);
            }
        }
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

    if view.slash_menu_block_id.is_some() || view.block_menu_id.is_some() {
        let e = entity.clone();
        let (width, height) = window.viewport_size();
        root = root.child(
            deferred(
                div()
                    .id("doc-menu-dismiss")
                    .w(width)
                    .h(height)
                    .block_mouse()
                    .on_click(move |_, _, app| {
                        e.update(app, |v, cx| {
                            v.slash_menu_block_id = None;
                            v.block_menu_id = None;
                            cx.notify();
                        })
                    }),
            )
            .with_priority(29)
            .with_bounds(Rect::xywh(0.0, 0.0, width, height)),
        );
    }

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

fn outline_visible(view: &OpenLarkAppView, profile: LayoutProfile) -> bool {
    view.doc_outline_open && profile.mode != LayoutMode::Compact
}

fn use_panel_sheet(view: &OpenLarkAppView, profile: LayoutProfile) -> bool {
    let outline = if outline_visible(view, profile) {
        221.0
    } else {
        0.0
    };
    crate::shell::workspace_width(view, profile) - outline < 680.0
}

fn canvas_width(view: &OpenLarkAppView, profile: LayoutProfile) -> f32 {
    let mut w = crate::shell::workspace_width(view, profile);
    if !use_panel_sheet(view, profile) {
        if view.doc_comments_open {
            w -= 301.0;
        } else if view.doc_extras.active_panel != doc_extras::DocSidePanel::None {
            w -= 321.0;
        }
    }
    if outline_visible(view, profile) {
        w -= 221.0;
    }
    w.max(0.0)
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
        .bg(theme.surface_subtle)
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
    window: &Window,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let canvas_w = canvas_width(view, profile);
    let compact = profile.mode == LayoutMode::Compact;
    let pad_x = if compact {
        16.0
    } else if canvas_w < 700.0 {
        12.0
    } else {
        28.0
    };
    let gutter_w = if compact { 0.0 } else { 44.0 };
    // Matching outer gutters keep the text itself centered in the remaining workspace.
    let page_max_w = if view.focus_layout.is_some() { 710.0 } else { 800.0 } + gutter_w;
    let page_w = (canvas_w - pad_x * 2.0 - gutter_w).min(page_max_w);
    let content_w = (page_w - gutter_w).max(120.0);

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

    // Reserve the cover affordance so hovering never shifts the title.
    let e_add_cover = entity.clone();
    let e_title_click = entity.clone();
    let e_title_key = entity.clone();
    let title_focused = window.is_focused(&view.doc_title_focus);

    let page_meta_controls = h_flex()
        .id("doc-cover-actions")
        .w_full()
        .pl(gutter_w)
        .h(24.0)
        .items_center()
        .when(!view.doc_locked, |d| {
            d.child(
                h_flex()
                    .id("doc-inline-add-cover")
                    .opacity(
                        if compact
                            || window.is_element_hovered(&"doc-cover-actions".into())
                            || window.is_element_hovered(&"doc-title-editable".into())
                        {
                            1.0
                        } else {
                            0.0
                        },
                    )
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
                    .child(icons::image_cover(14.0, theme.kit.text_secondary))
                    .child(
                        text(crate::i18n::t(view.admin_extras.locale, "doc.cover"))
                            .size(12.0)
                            .color(theme.kit.text_secondary),
                    ),
            )
        });

    let title_size = if compact { 25.0 } else { 32.0 };
    let title_box = div()
        .id("doc-title-editable")
        .w_full()
        .pl(gutter_w)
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
            content_w,
        ));

    let updated = match updated_at {
        "刚刚" => crate::i18n::t(view.admin_extras.locale, "doc.just_updated").to_string(),
        _ => format!(
            "{} {updated_at}",
            crate::i18n::t(view.admin_extras.locale, "doc.updated")
        ),
    };
    let e_distill = entity.clone();
    let author_line = h_flex()
        .id("doc-author-line")
        .w_full()
        .pl(gutter_w)
        .pt(2.0)
        .pb(if compact { 12.0 } else { 20.0 })
        .gap(7.0)
        .items_center()
        .flex_wrap()
        .child(super::editor_header::avatar(
            "doc-author-av",
            creator,
            creator,
            theme.kit.accent,
            21.0,
            theme,
        ))
        .child(text(creator).size(13.0).color(theme.kit.text_secondary))
        .child(div().w(1.0).h(12.0).mx(3.0).bg(theme.border_subtle))
        .child(text(updated).size(13.0).color(theme.kit.text_muted))
        .child(
            h_flex()
                .id("doc-distill-memory-btn")
                .h(22.0)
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
                        this.distill_active_doc_to_noema(tcx);
                        tcx.notify();
                    });
                })
                .child(icons::brain(12.0, theme.memory_accent))
                .child(
                    text(crate::i18n::t(view.admin_extras.locale, "doc.distill_memory"))
                        .size(11.0)
                        .weight(600)
                        .color(theme.memory_accent),
                ),
        );

    page = page
        .when(view.doc_cover_idx.is_none(), |d| {
            d.child(page_meta_controls)
        })
        .child(title_box)
        .child(author_line);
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
    let wiki = crate::workbench::knowledge::Inline::from_view(
        view, theme, entity.clone(), window, content_w,
    );

    for (idx, block) in view.doc_blocks.iter().enumerate() {
        if block.kind == BlockKind::Ordered {
            ordered_counter += 1;
        } else {
            ordered_counter = 0;
        }
        let is_focused = window.is_focused(&block.focus_handle);
        let is_active = is_focused || view.active_block_id == Some(block.id);
        let show_handles = !view.doc_locked
            && (window.is_element_hovered(&("doc-blk-row", idx).into())
                || view.slash_menu_block_id == Some(block.id)
                || view.block_menu_id == Some(block.id)
                || (is_focused && block.text.is_empty()));
        let is_sole_empty = view.doc_blocks.len() == 1
            && block.kind == BlockKind::Paragraph
            && block.text.is_empty();
        let is_find_hit = view.evidence_block==Some(block.id) || find_match_blocks.contains(&block.id);

        blocks_col = blocks_col.child(render_block_row(
            view,
            block,
            idx,
            ordered_counter,
            is_focused,
            is_active,
            show_handles,
            is_sole_empty,
            is_find_hit,
            &remote_cursors,
            compact,
            content_w,
            dark,
            theme,
            entity.clone(),
        ));
        if let Some(extra) = wiki.as_ref().and_then(|panel| panel.render(block, is_active)) {
            blocks_col = blocks_col.child(extra);
        }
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
    page=page.child(div().w_full().pt(24.).child(doc_extras::render_doc_reactions_bar(view,compact,theme,entity.clone())));
    if view.web_storage {
        let count:usize=view.doc_blocks.iter().map(|b|b.text.chars().count()).sum();
        let locale=view.admin_extras.locale;
        page=page.child(h_flex().id("doc-statistics").w_full().pt(4.).pl(gutter_w).gap(8.).justify_center().items_center()
             .child(text(format!("{count} {} · {} {}",locale.text("字","characters"),view.doc_blocks.len(),locale.text("个内容块","blocks"))).size(11.5).color(theme.kit.text_muted)));
    }
    page=page.child(end_spacer);

    h_flex()
        .w_full()
        .pl(pad_x)
        .pr(pad_x + gutter_w)
        .pt(if compact { 12.0 } else { 28.0 })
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
    show_handles: bool,
    is_sole_empty: bool,
    is_find_hit: bool,
    remote_cursors: &[RemoteDocCursor],
    compact: bool,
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
                .opacity(if show_handles { 1.0 } else { 0.0 })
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
                                this.slash_menu_scroll_y = None;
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
            content_w,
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
    if let Some(chip) = crate::workbench::references::shortcuts::paragraph(view,theme,&entity,&block.text) {
        surface_content = surface_content.child(chip);
    }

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
                crate::shell::SIDEBAR_WIDTH + 1.0
            } else {
                0.0
            };
            let outline_w = if !compact && view.doc_outline_open {
                221.0
            } else {
                0.0
            };
            let canvas_w = canvas_width(view, profile);
            let gutter = if compact { 0.0 } else { 44.0 };
            let page_left = sidebar_w + outline_w + ((canvas_w - 800.0) * 0.5 - gutter).max(12.0);
            let page_w = canvas_w.min(800.0 + gutter);
            let top_chrome = 53.0 + view.titlebar_inset + profile.safe_area.top;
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

    let min_y = (61.0 + view.titlebar_inset + profile.safe_area.top)
        .min((viewport_h - menu_h - 12.0).max(12.0));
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
    let menu_w = 256.0_f32.min(profile.viewport_width - 24.0);
    let mut group_count = 0;
    let mut prev_group = "";
    let mut active_bottom = 0.0;
    for (idx, item) in items.iter().enumerate() {
        if item.group != prev_group {
            prev_group = item.group;
            group_count += 1;
        }
        if view.slash_menu_index == idx {
            active_bottom = group_count as f32 * 22.0 + (idx + 1) as f32 * 30.0;
        }
    }
    let content_h = (group_count as f32 * 22.0 + items.len() as f32 * 30.0).max(36.0);
    let available = profile.viewport_height
        - profile.safe_area.top
        - profile.safe_area.bottom
        - view.titlebar_inset
        - 80.0;
    let menu_h = (content_h + 12.0).min(available.clamp(60.0, 408.0));
    let scroll = view
        .slash_menu_scroll_y
        .unwrap_or_else(|| (active_bottom - menu_h + 12.0).max(0.0))
        .min((content_h - menu_h + 12.0).max(0.0));
    let mut menu = v_flex().w_full();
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
                    h_flex().w_full().h(22.0).px(8.0).items_center().child(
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
                    .h(30.0)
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
    let popup = v_flex()
        .id("doc-slash-menu")
        .w(menu_w)
        .h(menu_h)
        .p(5.0)
        .rounded(8.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .shadow_md()
        .block_mouse()
        .child(
            VScroll::new("doc-slash-scroll", scroll, menu)
                .theme(theme.kit)
                .on_scroll(move |dy, max, _, app| {
                    entity.update(app, |v, cx| {
                        v.slash_menu_scroll_y = Some((scroll - dy).clamp(0.0, max));
                        cx.notify();
                    })
                }),
        );
    deferred(popup).with_priority(30).with_bounds(bounds)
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
                    .when(is_cur, |d| d.bg(theme.active_bg))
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

    let callout = view
        .doc_blocks
        .get(block_idx)
        .filter(|b| b.kind == BlockKind::Callout);
    if let Some(block) = callout {
        let mut colors = h_flex()
            .w_full()
            .h(26.0)
            .gap(8.0)
            .items_center()
            .justify_center();
        for (i, tone) in CalloutTone::ALL.into_iter().enumerate() {
            let e = entity.clone();
            let accent = tone
                .palette(matches!(
                    theme.kit.mode,
                    ThemeMode::Dark | ThemeMode::HighContrastDark
                ))
                .accent;
            colors = colors.child(
                h_flex()
                    .id(("doc-callout-tone", i))
                    .w(23.0)
                    .h(23.0)
                    .items_center()
                    .justify_center()
                    .rounded(12.0)
                    .cursor_pointer()
                    .when(tone == block.callout_tone, |d| {
                        d.border_1().border_color(accent)
                    })
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e.update(app, |v, cx| {
                            if !v.doc_locked {
                                v.set_callout_tone(block_id, tone, cx);
                                v.block_menu_id = None;
                                cx.notify();
                            }
                        })
                    })
                    .child(div().w(15.0).h(15.0).rounded(8.0).bg(accent)),
            );
        }
        conv_col = conv_col.child(colors);
    }
    let menu_w = 236.0_f32;
    let menu_h = if callout.is_some() { 282.0 } else { 252.0 };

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
fn wrap_byte_ranges(raw: &str, max_px: f32, font_size: f32, bold: bool) -> Vec<(usize, usize)> {
    let limit = (max_px - 6.0).max(font_size);
    let mut ranges = Vec::new();
    let mut offset = 0;
    for line in raw.split('\n') {
        let mut start = 0;
        let mut last_break = 0;
        let mut width = 0.0;
        for (pos, ch) in line.char_indices() {
            let advance = measure_char_px(ch, font_size, bold);
            if pos > start && width + advance > limit {
                let end = if last_break > start { last_break } else { pos };
                ranges.push((offset + start, offset + end));
                start = end;
                width = measure_text_px(&line[start..pos], font_size, bold);
            }
            width += advance;
            let after = pos + ch.len_utf8();
            // Keep opening and closing punctuation with the surrounding CJK text.
            if (ch.is_whitespace() || !ch.is_ascii())
                && !"（《「『【〈“‘".contains(ch)
                && !line[after..]
                    .starts_with(|next: char| "，。！？、：；）》」』】〉”’".contains(next))
            {
                last_break = after;
            }
        }
        ranges.push((offset + start, offset + line.len()));
        offset += line.len() + 1;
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
                                div().w(w).min_w(0.0).max_w(w).flex_shrink_0().child(
                                    text(s)
                                        .no_truncate()
                                        .size(font_size)
                                        .weight(weight)
                                        .color(color),
                                ),
                            );
                        }
                    }
                    RichSpan::Bold(s) => {
                        if !s.is_empty() {
                            let w = measure_text_px(&s, font_size, true).ceil();
                            row = row.child(
                                div().w(w).min_w(0.0).max_w(w).flex_shrink_0().child(
                                    text(s)
                                        .no_truncate()
                                        .size(font_size)
                                        .weight(700)
                                        .color(color),
                                ),
                            );
                        }
                    }
                    RichSpan::Code { text: s, bold } => {
                        let inner_w = measure_text_px(&s, code_size, bold).ceil() + 5.0;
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
                                                .no_truncate()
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

    let ranges = wrap_byte_ranges(raw, max_line_px, font_size, weight >= 600);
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

#[cfg(test)]
mod tests {
    use super::wrap_byte_ranges;

    #[test]
    fn narrow_titles_preserve_utf8_offsets_and_punctuation() {
        let text = "文档的效果。\n《标题》";
        let lines: Vec<_> = wrap_byte_ranges(text, 106.0, 20.0, true)
            .into_iter()
            .map(|(start, end)| &text[start..end])
            .collect();
        assert_eq!(lines, ["文档的效", "果。", "《标题》"]);
    }
}
