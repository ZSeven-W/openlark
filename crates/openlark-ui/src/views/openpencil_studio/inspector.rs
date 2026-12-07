use super::*;

pub(super) fn render(
    view: &OpenLarkAppView,
    resolved_nodes: &[openlark_core::openpencil::ResolvedOpNode],
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let st = &view.openpencil;
    let page_idx = st.active_page();

    let mut tabs = h_flex().gap(4.0).items_center();
    for (ti, (tab, key)) in [
        (OpInspectorTab::Design, "op.design_tab"),
        (OpInspectorTab::Code, "op.code"),
        (OpInspectorTab::Lint, "op.lint"),
    ]
    .into_iter()
    .enumerate()
    {
        let active = st.right_tab == tab;
        let e_tab = entity.clone();
        tabs = tabs.child(studio_chip(
            ("op-right-tab", ti),
            t(locale, key),
            active,
            false,
            theme,
            move |app| {
                e_tab.update(app, |this, tcx| {
                    this.openpencil.right_tab = tab;
                    this.openpencil.inspector_scroll_y = 0.0;
                    tcx.notify();
                });
            },
        ));
    }

    let mut rail = v_flex().w_full().gap(10.0).p(12.0);

    match st.right_tab {
        OpInspectorTab::Design => {
            if let Some(node) = resolved_nodes
                .iter()
                .find(|n| Some(&n.id) == st.selected_node_id.as_ref())
            {
                rail = rail.child(properties(view, node, theme, entity.clone()));
            } else {
                let page = st.doc.pages.get(page_idx).map_or("", |p| p.name.as_str());
                rail = rail
                    .child(section(t(locale, "op.pages"), theme))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(text(page).size(13.0).color(theme.kit.text_primary))
                            .child(
                                text(format!(
                                    "{} {}",
                                    resolved_nodes.len(),
                                    t(locale, "op.layers")
                                ))
                                .size(12.0)
                                .color(theme.kit.text_secondary),
                            ),
                    )
                    .child(div().w_full().h(1.0).bg(theme.kit.border))
                    .child(
                        text(t(locale, "op.select_hint"))
                            .size(12.0)
                            .color(theme.kit.text_secondary),
                    );
            }
        }
        OpInspectorTab::Code => {
            let code = export_op_code(&st.doc, page_idx, st.code_target);
            let mut tgt_row = h_flex().gap(4.0).flex_wrap().items_center();
            for (ti, (tgt, lbl)) in [
                (OpCodeTarget::HtmlTailwind, "HTML"),
                (OpCodeTarget::ReactJsx, "React"),
                (OpCodeTarget::CssVariables, "CSS"),
                (OpCodeTarget::ArkTs, "ArkTS"),
            ]
            .into_iter()
            .enumerate()
            {
                let active = st.code_target == tgt;
                let e_t = entity.clone();
                tgt_row = tgt_row.child(studio_chip(
                    ("op-studio-code-tgt", ti),
                    lbl,
                    active,
                    false,
                    theme,
                    move |app| {
                        e_t.update(app, |this, tcx| {
                            this.openpencil.code_target = tgt;
                            tcx.notify();
                        });
                    },
                ));
            }
            let mut code_col = v_flex()
                .id("op-studio-code-pre")
                .w_full()
                .p(9.0)
                .gap(2.0)
                .rounded(7.0)
                .bg(theme.sidebar_bg);
            for line in crate::text_wrap::wrap_text_lines(&code, 33) {
                code_col = code_col.child(
                    text(line)
                        .font_family("monospace")
                        .size(11.5)
                        .color(theme.kit.text_primary),
                );
            }
            rail = rail.child(tgt_row).child(code_col);
        }
        OpInspectorTab::Lint => {
            let issues = lint_op_document(&st.doc, page_idx);
            let mut list = v_flex().id("op-studio-lint-list").w_full().gap(6.0);
            if issues.is_empty() {
                list = list.child(
                    text(t(locale, "op.no_warnings"))
                        .size(12.0)
                        .weight(500)
                        .color(Color::rgb_u8(0x00, 0xB4, 0x2A)),
                );
            } else {
                for (li, issue) in issues.iter().enumerate() {
                    let sev_col = match issue.severity {
                        OpLintSeverity::Error => Color::rgb_u8(0xF5, 0x4A, 0x45),
                        OpLintSeverity::Warning => Color::rgb_u8(0xFF, 0x7D, 0x00),
                        OpLintSeverity::Info => theme.kit.accent,
                    };
                    let nid = issue.node_id.clone();
                    let e_sel = entity.clone();
                    list = list.child(
                        v_flex()
                            .id(("op-studio-lint-item", li))
                            .w_full()
                            .p(7.0)
                            .gap(2.0)
                            .rounded(6.0)
                            .bg(theme.canvas_bg)
                            .border_1()
                            .border_color(theme.kit.border)
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_sel.update(app, |this, tcx| {
                                    this.studio_select_node(Some(nid.clone()), tcx);
                                    this.openpencil.right_tab = OpInspectorTab::Design;
                                    tcx.notify();
                                });
                            })
                            .child(
                                text(format!("[{}]", issue.rule))
                                    .size(10.5)
                                    .weight(700)
                                    .color(sev_col),
                            )
                            .child(
                                text(issue.message.clone())
                                    .size(11.0)
                                    .color(theme.kit.text_primary),
                            ),
                    );
                }
            }
            rail = rail.child(list);
        }
    }

    let close = entity.clone();
    let head = h_flex()
        .w_full()
        .h(42.0)
        .flex_shrink_0()
        .px(8.0)
        .items_center()
        .justify_between()
        .child(tabs)
        .child(
            icons::icon_button(
                "op-close-inspector",
                icons::close(16.0, theme.kit.text_secondary),
                26.0,
                theme.hover_bg,
                move |_, _, app| {
                    close.update(app, |v, cx| {
                        v.openpencil.inspector_open = false;
                        v.openpencil.compact_right_drawer_open = false;
                        cx.notify();
                    })
                },
            )
            .a11y_label(t(locale, "common.close")),
        );
    v_flex()
        .id("op-studio-right-rail")
        .w(280.0)
        .h_full()
        .flex_shrink_0()
        .bg(theme.canvas_bg)
        .child(head)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            div().w_full().flex_1().min_h(0.0).child(
                VScroll::new("op-properties-scroll", st.inspector_scroll_y, rail)
                    .theme(theme.kit)
                    .on_scroll(move |dy, max, _, app| {
                        entity.update(app, |v, cx| {
                            v.openpencil.inspector_scroll_y =
                                (v.openpencil.inspector_scroll_y - dy).clamp(0.0, max);
                            cx.notify();
                        })
                    }),
            ),
        )
}

fn section(label: &str, theme: OpenLarkTheme) -> Div {
    div().w_full().py(3.0).child(
        text(label)
            .size(12.5)
            .weight(600)
            .color(theme.kit.text_primary),
    )
}

fn properties(
    view: &OpenLarkAppView,
    node: &openlark_core::openpencil::ResolvedOpNode,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let ink = theme.kit.text_secondary;
    let st = &view.openpencil;
    let nid = &node.id;
    let mut actions = h_flex().gap(1.0).items_center().flex_shrink_0();
    for (i, (id, icon, key)) in [
        (
            "op-prop-vis",
            layers::visibility_icon(node.visible, ink),
            "op.visibility",
        ),
        (
            "op-prop-lck",
            icons::lock(node.locked, 14.0, ink),
            "op.lock_layer",
        ),
        ("op-prop-dup", icons::copy(15.0, ink), "common.duplicate"),
        ("op-prop-del", icons::trash(15.0, ink), "common.delete"),
    ]
    .into_iter()
    .enumerate()
    {
        let e = entity.clone();
        let target = nid.clone();
        actions = actions.child(
            icons::icon_button(id, icon, 23.0, theme.hover_bg, move |_, _, app| {
                e.update(app, |v, cx| {
                    match i {
                        0 => v.studio_toggle_visible(&target, cx),
                        1 => v.studio_toggle_locked(&target, cx),
                        2 => {
                            v.studio_duplicate_selected(cx);
                        }
                        _ => {
                            v.studio_delete_selected(cx);
                        }
                    }
                    cx.notify();
                })
            })
            .a11y_label(t(locale, key)),
        );
    }

    let fields = |key, label, value| numeric(node, key, label, value, theme, entity.clone());
    let divider = || div().w_full().h(1.0).my(6.0).bg(theme.kit.border);
    let mut col = v_flex()
        .id("op-prop-inspector")
        .w_full()
        .gap(8.0)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(layers::layer_icon(node.kind.as_str(), ink))
                .child(
                    div().flex_1().min_w(0.0).overflow_hidden().child(
                        text(node.name.clone())
                            .size(13.0)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    ),
                )
                .child(actions),
        )
        .child(divider())
        .child(section(t(locale, "op.geometry"), theme))
        .child(
            h_flex()
                .w_full()
                .gap(8.0)
                .child(fields("op-prop-x", "X", node.x))
                .child(fields("op-prop-y", "Y", node.y)),
        )
        .child(
            h_flex()
                .w_full()
                .gap(8.0)
                .child(fields("op-prop-w", "W", node.width))
                .child(fields("op-prop-h", "H", node.height)),
        );
    let is_text = node.kind == OpNodeKind::Text;
    if !is_text {
        col = col.child(h_flex().w_full().child(fields(
            "op-prop-r",
            t(locale, "op.radius"),
            node.corner_radius,
        )));
    }

    let mut input_theme = theme.kit;
    input_theme.density = Density::Compact;
    input_theme.surface = theme.sidebar_bg;
    input_theme.border = theme.sidebar_bg;
    input_theme.radius_md = 6.0;
    let key = if is_text { "op.font" } else { "op.layer_name" };
    let e = entity.clone();
    let target = nid.clone();
    let txt = st.prop_text_input.clone();
    col = col
        .child(divider())
        .child(section(t(locale, key), theme))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(
                    div()
                        .flex_1()
                        .min_w(0.0)
                        .child(Input::new("op-prop-txt-in", txt.clone()).theme(input_theme)),
                )
                .child(
                    icons::icon_button(
                        "op-prop-txt-ok",
                        icons::check(16.0, theme.kit.accent),
                        28.0,
                        theme.active_bg,
                        move |_, _, app| {
                            let value = txt.read(app).value().to_owned();
                            e.update(app, |v, cx| {
                                v.studio_update_text(&target, &value, cx);
                                cx.notify();
                            });
                        },
                    )
                    .a11y_label(t(locale, "op.apply")),
                ),
        );
    if is_text {
        col = col.child(h_flex().w_full().child(fields(
            "op-prop-fs",
            t(locale, "op.size"),
            node.font_size,
        )));
    }
    let mut colors = h_flex().w_full().items_center().justify_between();
    for (i, (hex, name)) in OP_COLOR_SWATCHES.iter().copied().enumerate() {
        let e = entity.clone();
        let target = nid.clone();
        let color = parse_op_color(hex, 1.0).unwrap_or(ink);
        let current = node
            .fill_hex
            .as_deref()
            .is_some_and(|f| f.eq_ignore_ascii_case(hex));
        colors = colors.child(
            div()
                .id(("op-prop-swatch", i))
                .w(26.0)
                .h(26.0)
                .p(2.0)
                .rounded(7.0)
                .border_1()
                .border_color(if current {
                    theme.kit.accent
                } else {
                    theme.canvas_bg
                })
                .cursor_pointer()
                .hover(|s| s.border_color(theme.kit.accent))
                .a11y_label(name)
                .on_click(move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.studio_update_fill(&target, hex, cx);
                        cx.notify();
                    })
                })
                .child(
                    div()
                        .size_full()
                        .rounded(4.0)
                        .bg(color)
                        .border_1()
                        .border_color(theme.kit.border),
                ),
        );
    }
    let fill = st.prop_fill_input.clone();
    let target = nid.clone();
    col.child(divider())
        .child(section(t(locale, "op.fill"), theme))
        .child(
            h_flex()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(
                    div()
                        .w(24.0)
                        .h(24.0)
                        .rounded(5.0)
                        .border_1()
                        .border_color(theme.kit.border)
                        .bg(node
                            .fill_hex
                            .as_deref()
                            .and_then(|s| parse_op_color(s, node.opacity))
                            .unwrap_or(theme.sidebar_bg)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(0.0)
                        .child(Input::new("op-prop-fill-in", fill.clone()).theme(input_theme)),
                )
                .child(
                    icons::icon_button(
                        "op-prop-fill-ok",
                        icons::check(16.0, theme.kit.accent),
                        28.0,
                        theme.active_bg,
                        move |_, _, app| {
                            let value = fill.read(app).value().trim().to_owned();
                            if !value.is_empty() {
                                entity.update(app, |v, cx| {
                                    v.studio_update_fill(&target, &value, cx);
                                    cx.notify();
                                });
                            }
                        },
                    )
                    .a11y_label(t(locale, "op.apply")),
                ),
        )
        .child(colors)
}

fn numeric(
    node: &openlark_core::openpencil::ResolvedOpNode,
    key: &'static str,
    label: &str,
    value: f32,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let mut field = h_flex()
        .id(key)
        .h(30.0)
        .flex_1()
        .min_w(0.0)
        .items_center()
        .rounded(6.0)
        .gap(5.0)
        .pl(9.0)
        .pr(3.0)
        .bg(theme.sidebar_bg)
        .child(text(label).size(12.0).color(theme.kit.text_secondary))
        .child(
            div().flex_1().child(
                text(format!("{value:.0}"))
                    .size(12.5)
                    .weight(500)
                    .color(theme.kit.text_primary),
            ),
        );
    let (w, h) = (node.width, node.height);
    for (i, sign) in [-1.0, 1.0].into_iter().enumerate() {
        let id = node.id.clone();
        let e = entity.clone();
        let ink = theme.kit.text_secondary;
        let icon = if i == 0 {
            chrome::stroke("M4 12H20", 13.0, ink)
        } else {
            icons::add(13.0, ink)
        };
        field = field.child(icons::icon_button(
            (key, i),
            icon,
            18.0,
            theme.hover_bg,
            move |ev, _, app| {
                let delta = if ev.modifiers.contains(jian_ui::Modifiers::SHIFT) {
                    sign * 10.0
                } else {
                    sign
                };
                e.update(app, |v, cx| {
                    match key {
                        "op-prop-x" => v.studio_move_node(&id, delta, 0.0, true, cx),
                        "op-prop-y" => v.studio_move_node(&id, 0.0, delta, true, cx),
                        "op-prop-w" => v.studio_resize_node(&id, w + delta, h, true, cx),
                        "op-prop-h" => v.studio_resize_node(&id, w, h + delta, true, cx),
                        "op-prop-r" => v.studio_adjust_corner_radius(&id, delta, cx),
                        "op-prop-fs" => v.studio_adjust_font_size(&id, delta, cx),
                        _ => false,
                    };
                    cx.notify();
                });
            },
        ));
    }
    field
}
