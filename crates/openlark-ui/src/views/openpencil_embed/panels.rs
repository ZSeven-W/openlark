//! Embed block sub-panels: the selection quick-edit bar, Code and Lint views,
//! and the small shared controls (chips, zoom, dividers).

use super::*;
use crate::views::openpencil_studio::layer_icon;
use openlark_core::openpencil::ResolvedOpNode;

const CODE_PREVIEW_LINES: usize = 24;

/// `color` with its alpha replaced by `alpha`.
pub(super) fn tint(color: Color, alpha: f32) -> Color {
    Color { a: alpha, ..color }
}

pub(super) fn hairline(theme: OpenLarkTheme) -> Div {
    div().w_full().h(1.0).flex_shrink_0().bg(theme.kit.border)
}

pub(super) fn zoom_controls(
    bid: u64,
    idx: usize,
    zoom: f32,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let mut row = h_flex().gap(1.0).items_center();
    for (id, label, delta) in [
        ("op-blk-zout", "−".to_owned(), -0.15),
        ("op-blk-zfit", format!("{:.0}%", zoom * 100.0), 0.0),
        ("op-blk-zin", "+".to_owned(), 0.15),
    ] {
        let e = entity.clone();
        let reset = delta == 0.0;
        row = row.child(
            h_flex()
                .id((id, idx))
                .w(if reset { 46.0 } else { 26.0 })
                .h(26.0)
                .rounded(6.0)
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    e.update(app, |v, cx| {
                        let state = v.openpencil.embed_blocks.entry(bid).or_default();
                        let next = if reset {
                            1.0
                        } else {
                            (state.zoom_scale + delta).clamp(0.4, 2.5)
                        };
                        if reset {
                            state.manual_view = None;
                        } else if let Some((size, tr)) = &mut state.manual_view {
                            let center = *size * 0.5;
                            let ratio = next / state.zoom_scale;
                            tr.pan = center - (center - tr.pan) * ratio;
                            tr.zoom *= ratio;
                        }
                        state.zoom_scale = next;
                        cx.notify();
                    })
                })
                .child(
                    text(label)
                        .size(if reset { 12.0 } else { 16.0 })
                        .color(theme.kit.text_secondary),
                ),
        );
    }
    row
}

/// Borderless toolbar toggle; `active` renders it as the selected segment.
pub(super) fn toolbar_chip(
    id: impl Into<ElementId>,
    label: &str,
    active: bool,
    theme: OpenLarkTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .h(26.0)
        .px(9.0)
        .items_center()
        .rounded(6.0)
        .when(active, |d| d.bg(tint(theme.kit.accent, 0.10)))
        .cursor_pointer()
        .hover(|s| s.bg(theme.hover_bg))
        .on_click(move |_, win, app| on_click(win, app))
        .child(
            text(label.to_string())
                .size(12.0)
                .weight(if active { 600 } else { 500 })
                .color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.text_primary
                }),
        )
}

/// Outlined pill used for picking one of several options (templates).
pub(super) fn option_chip(
    id: impl Into<ElementId>,
    label: &str,
    theme: OpenLarkTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .h(28.0)
        .px(11.0)
        .items_center()
        .rounded(14.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .cursor_pointer()
        .hover(|s| s.border_color(theme.kit.accent).bg(theme.hover_bg))
        .on_click(move |_, win, app| on_click(win, app))
        .child(
            text(label.to_string())
                .size(12.0)
                .weight(500)
                .color(theme.kit.text_primary),
        )
}

/// Quick-edit bar shown under the canvas for the selected layer.
#[allow(clippy::too_many_arguments)]
pub(super) fn selection_bar(
    view: &OpenLarkAppView,
    bid: u64,
    idx: usize,
    sel_id: &str,
    node: &ResolvedOpNode,
    content_w: f32,
    theme: OpenLarkTheme,
    entity: &Entity<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let accent = theme.kit.accent;
    let ink = theme.kit.text_secondary;
    let text_inp = view.openpencil.embed_text_input.clone();

    let name = if node.name.trim().is_empty() {
        node.id.clone()
    } else {
        node.name.clone()
    };
    let layer_pill = h_flex()
        .h(26.0)
        .px(8.0)
        .gap(5.0)
        .items_center()
        .flex_shrink_0()
        .max_w(150.0)
        .overflow_hidden()
        .rounded(6.0)
        .bg(tint(accent, 0.10))
        .child(layer_icon(node.kind.as_str(), accent))
        .child(text(name).size(12.0).weight(600).color(accent));

    let e_apply = entity.clone();
    let apply_id = sel_id.to_owned();
    let apply_inp = text_inp.clone();
    let editor = h_flex()
        .gap(6.0)
        .items_center()
        .when(content_w >= 560.0, |d| d.child(layer_pill))
        .child(
            div()
                .w((content_w - 330.0).clamp(110.0, 220.0))
                .child(Input::new(("op-blk-txt-in", idx), text_inp).theme(theme.kit)),
        )
        .child(toolbar_chip(
            ("op-blk-txt-ok", idx),
            t(locale, "op.apply"),
            false,
            theme,
            move |_, app| {
                let v = apply_inp.read(app).value().to_string();
                e_apply.update(app, |this, tcx| {
                    if !this.doc_locked {
                        this.openpencil_block_update_text(bid, &apply_id, &v, tcx);
                        tcx.notify();
                    }
                });
            },
        ));

    let mut swatches = h_flex().gap(5.0).items_center();
    for (si, (hex, _)) in OP_COLOR_SWATCHES.iter().enumerate() {
        let e = entity.clone();
        let nid = sel_id.to_owned();
        let hex_str = *hex;
        let col = parse_op_color(hex, 1.0).unwrap_or(accent);
        let current = node
            .fill_hex
            .as_deref()
            .is_some_and(|f| f.eq_ignore_ascii_case(hex));
        swatches = swatches.child(
            div()
                .id(("op-blk-swatch", idx * 16 + si))
                .w(20.0)
                .h(20.0)
                .p(2.0)
                .rounded(999.0)
                .border_1()
                .border_color(if current { accent } else { tint(accent, 0.0) })
                .cursor_pointer()
                .hover(|s| s.border_color(theme.kit.border_strong))
                .on_click(move |_, _, app| {
                    e.update(app, |this, tcx| {
                        if !this.doc_locked {
                            this.openpencil_block_update_fill(bid, &nid, hex_str, tcx);
                            tcx.notify();
                        }
                    });
                })
                .child(
                    div()
                        .w_full()
                        .h_full()
                        .rounded(999.0)
                        .bg(col)
                        .border_1()
                        .border_color(theme.kit.border),
                ),
        );
    }

    let e_dup = entity.clone();
    let e_del = entity.clone();
    let tools = h_flex()
        .gap(4.0)
        .items_center()
        .child(swatches)
        .child(div().w(1.0).h(16.0).mx(4.0).bg(theme.kit.border))
        .child(
            icons::icon_button(
                ("op-blk-dup", idx),
                icons::copy(15.0, ink),
                28.0,
                theme.hover_bg,
                move |_, _, app| {
                    e_dup.update(app, |this, tcx| {
                        if !this.doc_locked {
                            this.openpencil_block_duplicate_selected(bid, tcx);
                            tcx.notify();
                        }
                    });
                },
            )
            .a11y_label(t(locale, "common.duplicate")),
        )
        .child(
            icons::icon_button(
                ("op-blk-del", idx),
                icons::trash(15.0, theme.kit.destructive),
                28.0,
                theme.hover_bg,
                move |_, _, app| {
                    e_del.update(app, |this, tcx| {
                        if !this.doc_locked {
                            this.openpencil_block_delete_selected(bid, tcx);
                            tcx.notify();
                        }
                    });
                },
            )
            .a11y_label(t(locale, "common.delete")),
        );

    h_flex()
        .id(("op-blk-sel-bar", idx))
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(10.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .bg(theme.sidebar_bg)
        .child(editor)
        .child(tools)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn code_view(
    op_doc: &OpDocument,
    page_idx: usize,
    st: &OpenPencilEmbedBlockState,
    bid: u64,
    idx: usize,
    dark: bool,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: &Entity<OpenLarkAppView>,
) -> Div {
    let code = export_op_code(op_doc, page_idx, st.code_target);
    let mut targets = h_flex()
        .gap(2.0)
        .p(2.0)
        .items_center()
        .rounded(8.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border);
    for (ti, (tgt, lbl)) in [
        (OpCodeTarget::HtmlTailwind, "HTML + Tailwind"),
        (OpCodeTarget::ReactJsx, "React JSX"),
        (OpCodeTarget::CssVariables, "CSS Vars"),
        (OpCodeTarget::ArkTs, "ArkTS"),
    ]
    .into_iter()
    .enumerate()
    {
        let e = entity.clone();
        targets = targets.child(toolbar_chip(
            ("op-blk-code-tgt", idx * 8 + ti),
            lbl,
            st.code_target == tgt,
            theme,
            move |_, app| {
                e.update(app, |this, tcx| {
                    this.openpencil
                        .embed_blocks
                        .entry(bid)
                        .or_default()
                        .code_target = tgt;
                    tcx.notify();
                });
            },
        ));
    }

    let total = code.lines().count();
    let gutter_w = 14.0 + 7.0 * total.min(CODE_PREVIEW_LINES).to_string().len() as f32;
    let mut lines = v_flex().w_full().gap(3.0);
    for (n, line) in code.lines().take(CODE_PREVIEW_LINES).enumerate() {
        lines = lines.child(
            h_flex()
                .w_full()
                .gap(10.0)
                .overflow_hidden()
                .child(
                    div().w(gutter_w).flex_shrink_0().child(
                        text(format!("{}", n + 1))
                            .font_family("monospace")
                            .size(11.5)
                            .color(theme.kit.text_muted),
                    ),
                )
                .child(
                    text(line)
                        .font_family("monospace")
                        .size(12.0)
                        .color(theme.kit.text_primary),
                ),
        );
    }
    if total > CODE_PREVIEW_LINES {
        lines = lines.child(
            text(
                t(locale, "op.more_lines")
                    .replace("{n}", &(total - CODE_PREVIEW_LINES).to_string()),
            )
            .size(11.5)
            .color(theme.kit.text_muted),
        );
    }

    v_flex()
        .w_full()
        .child(
            h_flex()
                .w_full()
                .px(12.0)
                .py(8.0)
                .items_center()
                .bg(theme.sidebar_bg)
                .child(targets),
        )
        .child(hairline(theme))
        .child(
            div()
                .id(("op-blk-code-body", idx))
                .w_full()
                .overflow_hidden()
                .px(12.0)
                .py(12.0)
                .bg(if dark {
                    Color::rgb_u8(0x14, 0x16, 0x1B)
                } else {
                    Color::rgb_u8(0xFA, 0xFB, 0xFC)
                })
                .child(lines),
        )
}

pub(super) fn lint_view(
    op_doc: &OpDocument,
    page_idx: usize,
    bid: u64,
    idx: usize,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: &Entity<OpenLarkAppView>,
) -> Div {
    let issues = lint_op_document(op_doc, page_idx);
    let mut list = v_flex()
        .id(("op-blk-lint-body", idx))
        .w_full()
        .p(12.0)
        .gap(6.0);
    if issues.is_empty() {
        let ok = theme.kit.success;
        return list.child(
            h_flex()
                .w_full()
                .py(18.0)
                .gap(8.0)
                .items_center()
                .justify_center()
                .child(
                    h_flex()
                        .w(22.0)
                        .h(22.0)
                        .items_center()
                        .justify_center()
                        .rounded(999.0)
                        .bg(tint(ok, 0.14))
                        .child(icons::check(13.0, ok)),
                )
                .child(
                    text(t(locale, "op.no_warnings"))
                        .size(12.5)
                        .weight(500)
                        .color(theme.kit.text_secondary),
                ),
        );
    }
    for (li, issue) in issues.iter().take(12).enumerate() {
        let (sev_col, sev_key) = match issue.severity {
            OpLintSeverity::Error => (theme.kit.destructive, "op.lint_error"),
            OpLintSeverity::Warning => (theme.kit.warning, "op.lint_warning"),
            OpLintSeverity::Info => (theme.kit.accent, "op.lint_info"),
        };
        let nid = issue.node_id.clone();
        let e = entity.clone();
        list = list.child(
            h_flex()
                .id(("op-blk-lint-item", idx * 16 + li))
                .w_full()
                .px(10.0)
                .py(7.0)
                .gap(10.0)
                .items_center()
                .rounded(8.0)
                .border_1()
                .border_color(theme.kit.border)
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    e.update(app, |this, tcx| {
                        this.openpencil_block_select_node(bid, Some(nid.clone()), tcx);
                        this.openpencil
                            .embed_blocks
                            .entry(bid)
                            .or_default()
                            .view_mode = OpenPencilEmbedViewMode::Canvas;
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .h(20.0)
                        .px(7.0)
                        .flex_shrink_0()
                        .items_center()
                        .rounded(5.0)
                        .bg(tint(sev_col, 0.12))
                        .child(
                            text(t(locale, sev_key))
                                .size(11.0)
                                .weight(600)
                                .color(sev_col),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            text(issue.message.clone())
                                .size(12.0)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(issue.rule.clone())
                                .font_family("monospace")
                                .size(10.5)
                                .color(theme.kit.text_muted),
                        ),
                )
                .child(icons::chevron_right(12.0, theme.kit.text_muted)),
        );
    }
    list
}
