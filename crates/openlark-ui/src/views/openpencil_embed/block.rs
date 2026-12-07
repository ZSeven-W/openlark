//! Cloud Doc block chrome: header, optional panels (templates / import / AI)
//! and the live canvas. Code, Lint and the selection bar live in `panels`.

use super::panels::{
    code_view, hairline, lint_view, option_chip, selection_bar, tint, toolbar_chip, zoom_controls,
};
use super::*;
use crate::views::openpencil_studio::layer_icon;

#[allow(clippy::too_many_arguments)]
pub fn render_openpencil_block(
    view: &OpenLarkAppView,
    block: &DocBlock,
    idx: usize,
    content_w: f32,
    is_active: bool,
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let bid = block.id;
    let locale = view.admin_extras.locale;
    let locked = view.doc_locked;
    let default_state = OpenPencilEmbedBlockState::default();
    let st = view
        .openpencil
        .embed_blocks
        .get(&bid)
        .unwrap_or(&default_state);
    let op_doc = parse_block_op_doc(&block.text);
    let page_idx = st.page_idx.min(op_doc.pages.len().saturating_sub(1));
    let resolved_nodes = compute_scene_rects(&op_doc, page_idx);
    let narrow = content_w < 480.0;
    let canvas_h = (content_w * 0.52).clamp(220.0, 340.0);
    let selected = st
        .selected_node_id
        .as_ref()
        .filter(|_| is_active && !locked);
    let selected_node = selected
        .and_then(|id| resolved_nodes.iter().find(|node| &node.id == id))
        .cloned();

    let header = header(
        view,
        st,
        &op_doc,
        page_idx,
        resolved_nodes.len(),
        (bid, idx),
        narrow,
        theme,
        &entity,
    );
    let mut card = v_flex()
        .id(("doc-rich-openpencil", idx))
        .w_full()
        .my(10.0)
        .rounded(10.0)
        .border_1()
        .border_color(if selected.is_some() {
            theme.kit.accent
        } else {
            theme.kit.border
        })
        .when(selected.is_none(), |d| {
            d.hover(|s| s.border_color(theme.kit.border_strong))
        })
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .child(header)
        .child(hairline(theme));

    if !locked {
        if st.template_picker_open {
            card = card
                .child(template_strip(idx, bid, locale, theme, &entity))
                .child(hairline(theme));
        }
        if st.import_panel_open {
            card = card
                .child(import_panel(view, idx, bid, locale, theme, &entity))
                .child(hairline(theme));
        }
        if st.harness_bar_open {
            card = card
                .child(harness_bar(view, idx, bid, locale, theme, &entity))
                .child(hairline(theme));
        }
    }

    match st.view_mode {
        OpenPencilEmbedViewMode::Canvas => {
            let canvas = OpSceneCanvas::new(
                ("op-blk-canvas-el", idx),
                format!("embed-{bid}"),
                resolved_nodes,
            )
            .height(canvas_h)
            .fit_with_scale(st.zoom_scale, if narrow { 18.0 } else { 28.0 })
            .selected(selected.cloned())
            .guides(selected.is_some())
            .hovered(st.hovered_node_id.clone())
            .dark(dark)
            .manual_view(st.manual_view);
            let canvas_wrap = div()
                .id(("op-blk-canvas-wrap", idx))
                .w_full()
                .h(canvas_h)
                .relative()
                .overflow_hidden()
                .cursor(if locked {
                    CursorStyle::Default
                } else {
                    CursorStyle::Pointer
                });
            let canvas_wrap = Surface::Embed(bid)
                .bind(canvas_wrap, entity.clone())
                .child(canvas)
                .when(narrow, |d| {
                    d.child(
                        div()
                            .absolute()
                            .right(8.0)
                            .bottom(8.0)
                            .block_mouse()
                            .rounded(8.0)
                            .bg(theme.canvas_bg)
                            .border_1()
                            .border_color(theme.kit.border)
                            .child(zoom_controls(
                                bid,
                                idx,
                                st.zoom_scale,
                                theme,
                                entity.clone(),
                            )),
                    )
                });
            card = card.child(canvas_wrap);
            if let (Some(sel_id), Some(node)) = (selected, selected_node) {
                card = card.child(hairline(theme)).child(selection_bar(
                    view, bid, idx, sel_id, &node, content_w, theme, &entity,
                ));
            }
        }
        OpenPencilEmbedViewMode::Code => {
            card = card.child(code_view(
                &op_doc, page_idx, st, bid, idx, dark, locale, theme, &entity,
            ));
        }
        OpenPencilEmbedViewMode::Lint => {
            card = card.child(lint_view(
                &op_doc, page_idx, bid, idx, locale, theme, &entity,
            ));
        }
    }
    card
}

#[allow(clippy::too_many_arguments)]
fn header(
    view: &OpenLarkAppView,
    st: &OpenPencilEmbedBlockState,
    op_doc: &OpDocument,
    page_idx: usize,
    layer_count: usize,
    (bid, idx): (u64, usize),
    narrow: bool,
    theme: OpenLarkTheme,
    entity: &Entity<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let ink = theme.kit.text_secondary;
    let accent = theme.kit.accent;
    let title = if op_doc.name.trim().is_empty() {
        t(locale, "op.title").to_owned()
    } else {
        op_doc.name.clone()
    };
    let meta = format!(
        "OpenPencil · {}",
        t(locale, "op.meta_layers").replace("{n}", &layer_count.to_string())
    );

    let mut actions = h_flex().items_center().flex_shrink_0().gap(2.0);
    if op_doc.pages.len() > 1 {
        let e = entity.clone();
        actions = actions.child(
            h_flex()
                .id(("op-blk-pages", idx))
                .h(28.0)
                .px(8.0)
                .gap(4.0)
                .items_center()
                .max_w(if narrow { 56.0 } else { 120.0 })
                .rounded(6.0)
                .border_1()
                .border_color(theme.kit.border)
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.show_editor_menu(EditorMenu::Pages(bid));
                        cx.notify();
                    })
                })
                .child(layer_icon("frame", ink))
                .child(
                    text(if narrow {
                        format!("{}", page_idx + 1)
                    } else {
                        op_doc.pages[page_idx].name.clone()
                    })
                    .size(12.0)
                    .color(theme.kit.text_primary),
                )
                .child(icons::chevron_down(12.0, ink)),
        );
        actions = actions.child(div().w(6.0));
    }
    if st.view_mode != OpenPencilEmbedViewMode::Canvas {
        let e = entity.clone();
        actions = actions.child(toolbar_chip(
            ("op-blk-back", idx),
            t(locale, "op.canvas"),
            false,
            theme,
            move |_, app| {
                e.update(app, |v, cx| {
                    v.openpencil.embed_blocks.entry(bid).or_default().view_mode =
                        OpenPencilEmbedViewMode::Canvas;
                    cx.notify();
                });
            },
        ));
    } else if !narrow {
        actions = actions
            .child(zoom_controls(
                bid,
                idx,
                st.zoom_scale,
                theme,
                entity.clone(),
            ))
            .child(div().w(1.0).h(16.0).mx(6.0).bg(theme.kit.border));
    }
    if !view.doc_locked {
        let e = entity.clone();
        actions = actions.child(
            h_flex()
                .id(("op-blk-studio", idx))
                .h(28.0)
                .gap(6.0)
                .px(if narrow { 7.0 } else { 11.0 })
                .items_center()
                .rounded(14.0)
                .bg(tint(accent, 0.10))
                .a11y_role(jian_ui::accesskit::Role::Button)
                .a11y_label(t(locale, "op.open_studio"))
                .cursor_pointer()
                .hover(|s| s.bg(tint(accent, 0.18)))
                .on_click(move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.open_doc_block_in_openpencil_studio(bid, cx);
                        cx.notify();
                    })
                })
                .child(icons::edit(14.0, accent))
                .when(!narrow, |d| {
                    d.child(
                        text(t(locale, "op.open_studio"))
                            .size(12.5)
                            .weight(600)
                            .color(accent),
                    )
                }),
        );
    }
    let e = entity.clone();
    actions = actions.child(
        icons::icon_button(
            ("op-blk-more", idx),
            icons::more(17.0, ink),
            28.0,
            theme.hover_bg,
            move |_, _, app| {
                e.update(app, |v, cx| {
                    v.show_editor_menu(EditorMenu::Design(bid));
                    cx.notify();
                });
            },
        )
        .a11y_label(t(locale, "common.more"))
        .when(view.editor_menu == Some(EditorMenu::Design(bid)), |d| {
            d.bg(theme.hover_bg)
        }),
    );

    let badge = h_flex()
        .w(28.0)
        .h(28.0)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(7.0)
        .bg(tint(accent, 0.10))
        .child(icons::design_color(16.0));
    let titles = v_flex()
        .min_w(0.0)
        .gap(1.0)
        .overflow_hidden()
        .child(
            text(title)
                .size(13.5)
                .weight(600)
                .color(theme.kit.text_primary),
        )
        .when(!narrow, |d| {
            d.child(text(meta).size(11.0).color(theme.kit.text_muted))
        });
    h_flex()
        .id(("op-blk-header", idx))
        .w_full()
        .h(52.0)
        .pl(12.0)
        .pr(8.0)
        .gap(10.0)
        .items_center()
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .flex_1()
                .min_w(0.0)
                .items_center()
                .gap(10.0)
                .overflow_hidden()
                .child(badge)
                .child(titles),
        )
        .child(actions)
}

fn panel_row(id: impl Into<ElementId>, theme: OpenLarkTheme) -> Div {
    h_flex()
        .id(id)
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .bg(theme.sidebar_bg)
}

fn template_strip(
    idx: usize,
    bid: u64,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: &Entity<OpenLarkAppView>,
) -> Div {
    let mut strip = panel_row(("op-blk-tpl-strip", idx), theme)
        .flex_wrap()
        .gap(6.0)
        .child(
            text(t(locale, "op.templates"))
                .size(11.5)
                .weight(600)
                .color(theme.kit.text_secondary),
        );
    for (ti, choice) in ALL_TEMPLATE_CHOICES.iter().copied().enumerate() {
        let e = entity.clone();
        strip = strip.child(option_chip(
            ("op-blk-tpl-opt", idx * 8 + ti),
            template_label(choice, locale),
            theme,
            move |_, app| {
                e.update(app, |this, tcx| {
                    this.openpencil_block_apply_template(bid, choice, tcx);
                    tcx.notify();
                });
            },
        ));
    }
    strip
}

fn import_panel(
    view: &OpenLarkAppView,
    idx: usize,
    bid: u64,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: &Entity<OpenLarkAppView>,
) -> Div {
    let e = entity.clone();
    let input = view.openpencil.import_input.clone();
    panel_row(("op-blk-imp-panel", idx), theme)
        .child(
            div()
                .flex_1()
                .min_w(0.0)
                .child(Input::new(("op-blk-imp-in", idx), input.clone()).theme(theme.kit)),
        )
        .child(
            Button::new(("op-blk-imp-go", idx), t(locale, "op.import"))
                .primary()
                .size(ButtonSize::Sm)
                .theme(theme.kit)
                .on_click(move |_, app| {
                    let raw = input.read(app).value().to_string();
                    e.update(app, |this, tcx| {
                        if let Err(err) = this.openpencil_block_import_json(bid, &raw, tcx) {
                            this.push_toast(&err, ToastKind::Error, tcx);
                        }
                        tcx.notify();
                    });
                }),
        )
}

fn harness_bar(
    view: &OpenLarkAppView,
    idx: usize,
    bid: u64,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: &Entity<OpenLarkAppView>,
) -> Div {
    let e_gen = entity.clone();
    let e_cfg = entity.clone();
    let prompt = view.openpencil.harness_prompt_input.clone();
    panel_row(("op-blk-harness-bar", idx), theme)
        .child(icons::sparkles(16.0, theme.kit.accent))
        .child(
            div()
                .flex_1()
                .min_w(0.0)
                .child(Input::new(("op-blk-harness-in", idx), prompt.clone()).theme(theme.kit)),
        )
        .child(
            Button::new(("op-blk-harness-go", idx), t(locale, "op.harness_generate"))
                .primary()
                .size(ButtonSize::Sm)
                .theme(theme.kit)
                .on_click(move |_, app| {
                    let p = prompt.read(app).value().to_string();
                    e_gen.update(app, |this, tcx| {
                        this.openpencil_block_generate_with_harness(bid, &p, tcx);
                        tcx.notify();
                    });
                }),
        )
        .child(
            icons::icon_button(
                ("op-blk-harness-cfg", idx),
                icons::settings(15.0, theme.kit.text_secondary),
                28.0,
                theme.hover_bg,
                move |_, _, app| {
                    e_cfg.update(app, |this, tcx| {
                        this.open_settings(crate::views::settings::SettingsPage::AiDesign, tcx);
                        tcx.notify();
                    });
                },
            )
            .a11y_label(t(locale, "op.configure")),
        )
}
