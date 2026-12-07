use super::*;

pub(super) fn render(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
) -> Div {
    let locale = view.admin_extras.locale;
    let st = &view.openpencil;
    let page_idx = st.active_page();
    let e_add_page = entity.clone();

    let mut pages_col = v_flex().w_full().gap(2.0).child(
        h_flex()
            .w_full()
            .h(28.0)
            .px(6.0)
            .items_center()
            .justify_between()
            .child(
                text(t(locale, "op.pages"))
                    .size(12.0)
                    .weight(600)
                    .color(theme.kit.text_secondary),
            )
            .child(studio_chip(
                "op-add-page",
                "+",
                false,
                false,
                theme,
                move |app| {
                    e_add_page.update(app, |this, tcx| {
                        let next_n = this.openpencil.doc.pages.len() + 1;
                        let idx = this.openpencil.doc.add_page(format!("Page {next_n}"));
                        this.openpencil.active_page_idx = idx;
                        this.openpencil.auto_fit = true;
                        this.openpencil.inspector_open = false;
                        this.openpencil.selected_node_id = None;
                        this.sync_studio_to_linked_doc_block(tcx);
                        tcx.notify();
                    });
                },
            )),
    );

    for (pi, page) in st.doc.pages.iter().enumerate() {
        let active = pi == page_idx;
        let e_sel = entity.clone();
        let e_rm = entity.clone();
        let can_remove = st.doc.pages.len() > 1;
        pages_col = pages_col.child(
            h_flex()
                .id(("op-page-row", pi))
                .w_full()
                .px(8.0)
                .h(28.0)
                .rounded(5.0)
                .items_center()
                .justify_between()
                .cursor_pointer()
                .when(active, |d| d.bg(theme.active_bg))
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_sel.update(app, |this, tcx| {
                        this.openpencil.active_page_idx = pi;
                        this.openpencil.auto_fit = true;
                        this.openpencil.inspector_open = false;
                        this.openpencil.selected_node_id = None;
                        tcx.notify();
                    });
                })
                .child(
                    text(page.name.clone())
                        .size(12.0)
                        .weight(if active { 600 } else { 400 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                )
                .when(can_remove, |d| {
                    d.child(
                        div()
                            .id(("op-page-rm", pi))
                            .px(4.0)
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_rm.update(app, |this, tcx| {
                                    if this.openpencil.doc.remove_page(pi) {
                                        this.openpencil.active_page_idx =
                                            this.openpencil.active_page();
                                        this.sync_studio_to_linked_doc_block(tcx);
                                        tcx.notify();
                                    }
                                });
                            })
                            .child(text("×").size(12.0).color(theme.kit.text_muted)),
                    )
                }),
        );
    }

    let layers_col = layer_tree(view, theme, entity.clone(), window);
    let toggle = entity.clone();
    let switcher = h_flex()
        .id("op-layer-mode")
        .w_full()
        .h(36.0)
        .px(6.0)
        .items_center()
        .justify_between()
        .child(
            text(t(
                locale,
                if st.variables_open {
                    "op.variables"
                } else {
                    "op.layers"
                },
            ))
            .size(12.0)
            .color(theme.kit.text_secondary),
        )
        .child(
            icons::icon_button(
                "op-variables-toggle",
                if st.variables_open {
                    icons::list_view(15.0, theme.kit.text_secondary)
                } else {
                    chrome::braces(theme.kit.text_secondary)
                },
                24.0,
                theme.hover_bg,
                move |_, _, app| {
                    toggle.update(app, |v, cx| {
                        v.openpencil.variables_open = !v.openpencil.variables_open;
                        v.openpencil.layer_scroll_y = 0.0;
                        cx.notify();
                    })
                },
            )
            .a11y_label(t(
                locale,
                if st.variables_open {
                    "op.layers"
                } else {
                    "op.variables"
                },
            )),
        );

    // Design Variables tokens
    let mut vars_col = v_flex().w_full().px(6.0).gap(5.0);
    for (vi, (key, var)) in st.doc.variables.iter().enumerate() {
        let val_str = var
            .value
            .as_str()
            .map(ToString::to_string)
            .unwrap_or_else(|| var.value.to_string());
        let swatch = parse_op_color(&val_str, 1.0);
        vars_col = vars_col.child(
            h_flex()
                .id(("op-var-row", vi))
                .w_full()
                .px(6.0)
                .py(3.0)
                .gap(6.0)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .gap(5.0)
                        .items_center()
                        .when_some(swatch, |d, c| {
                            d.child(
                                div()
                                    .w(11.0)
                                    .h(11.0)
                                    .rounded(3.0)
                                    .bg(c)
                                    .border_1()
                                    .border_color(theme.kit.border),
                            )
                        })
                        .child(
                            text(format!("${key}"))
                                .size(12.0)
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(text(val_str).size(11.5).color(theme.kit.text_secondary)),
        );
    }

    let name_in = st.new_var_name_input.clone();
    let val_in = st.new_var_value_input.clone();
    let e_add_var = entity.clone();
    vars_col = vars_col.child(
        h_flex()
            .w_full()
            .gap(4.0)
            .pt(4.0)
            .items_center()
            .child(
                div()
                    .flex_1()
                    .child(Input::new("op-new-var-name", name_in.clone()).theme(theme.kit)),
            )
            .child(
                div()
                    .w(72.0)
                    .child(Input::new("op-new-var-val", val_in.clone()).theme(theme.kit)),
            )
            .child(studio_chip(
                "op-add-var-btn",
                "+",
                false,
                false,
                theme,
                move |app| {
                    let k = name_in.read(app).value().trim().to_string();
                    let v = val_in.read(app).value().trim().to_string();
                    if k.is_empty() || v.is_empty() {
                        return;
                    }
                    e_add_var.update(app, |this, tcx| {
                        this.studio_push_undo();
                        let var = if v.starts_with('#') {
                            OpVariable::color(v)
                        } else if let Ok(num) = v.parse::<f32>() {
                            OpVariable::number(num)
                        } else {
                            OpVariable::string(v)
                        };
                        this.openpencil.doc.set_variable(k, var);
                        this.sync_studio_to_linked_doc_block(tcx);
                        tcx.notify();
                    });
                },
            )),
    );

    let content = v_flex()
        .w_full()
        .px(6.0)
        .py(6.0)
        .child(pages_col)
        .child(div().w_full().h(1.0).my(6.0).bg(theme.kit.border))
        .child(switcher)
        .child(if st.variables_open {
            vars_col
        } else {
            layers_col
        });
    div()
        .id("op-studio-left-rail")
        .w(240.0)
        .h_full()
        .flex_shrink_0()
        .bg(theme.canvas_bg)
        .child(
            VScroll::new("op-layers-scroll", st.layer_scroll_y, content)
                .theme(theme.kit)
                .on_scroll(move |dy, max, _, app| {
                    entity.update(app, |v, cx| {
                        v.openpencil.layer_scroll_y =
                            (v.openpencil.layer_scroll_y - dy).clamp(0.0, max);
                        cx.notify();
                    })
                }),
        )
}

pub(crate) fn layer_icon(kind: &str, color: Color) -> icons::SvgIcon {
    let tool = match kind {
        "frame" => OpStudioTool::Frame,
        "text" => OpStudioTool::Text,
        "ellipse" => OpStudioTool::Ellipse,
        "line" => OpStudioTool::Line,
        "path" => return icons::design(13.0, color),
        _ => OpStudioTool::Rect,
    };
    tool_icon(tool, 13.0, color)
}

pub(super) fn visibility_icon(visible: bool, color: Color) -> icons::SvgIcon {
    let mut layers = vec![
        icons::IconLayer::Stroke {
            d: "M2 12C7 3 17 3 22 12C17 21 7 21 2 12Z",
            color,
            width: 1.7,
        },
        icons::IconLayer::StrokeOval {
            cx: 12.0,
            cy: 12.0,
            r: 3.0,
            viewbox: 24.0,
            color,
            width: 1.7,
        },
    ];
    if !visible {
        layers.push(icons::IconLayer::Stroke {
            d: "M3 3L21 21",
            color,
            width: 1.8,
        });
    }
    icons::SvgIcon::new(14.0, layers)
}

fn layer_tree(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
) -> Div {
    let st = &view.openpencil;
    let page = st.active_page();
    let locale = view.admin_extras.locale;
    let ink = theme.kit.text_secondary;
    let mut rows = v_flex().w_full().gap(1.0);
    let Some(current) = st.doc.pages.get(page) else {
        return rows;
    };
    let mut stack: Vec<_> = current.children.iter().rev().map(|n| (n, 0usize)).collect();
    let mut idx = 0usize;
    while let Some((node, depth)) = stack.pop() {
        let id = node.id.clone();
        let collapsed = st.collapsed_layers.contains(&(page, id.clone()));
        let parent = !node.children.is_empty();
        if parent && !collapsed {
            stack.extend(node.children.iter().rev().map(|n| (n, depth + 1)));
        }
        let selected = st.selected_node_id.as_ref() == Some(&id);
        let hovered = window.is_element_hovered(&ElementId::from(("op-layer-row", idx)));
        let controls = hovered
            || selected
            || node.locked
            || !node.visible
            || theme.kit.density == Density::Touch;
        let item = entity.clone();
        let sel_id = id.clone();
        let mut row = h_flex()
            .id(("op-layer-row", idx))
            .w_full()
            .h(28.0)
            .pl(3.0 + depth.min(6) as f32 * 15.0)
            .pr(5.0)
            .gap(4.0)
            .items_center()
            .rounded(5.0)
            .cursor_pointer()
            .when(selected, |d| d.bg(theme.active_bg))
            .when(!selected, |d| d.hover(|s| s.bg(theme.hover_bg)))
            .on_click(move |_, _, app| {
                item.update(app, |v, cx| {
                    v.studio_select_node(Some(sel_id.clone()), cx);
                    v.openpencil.compact_left_drawer_open = false;
                    v.openpencil.right_tab = OpInspectorTab::Design;
                    cx.notify();
                })
            });
        if parent {
            let key = id.clone();
            let e = entity.clone();
            row = row.child(
                icons::icon_button(
                    ("op-layer-fold", idx),
                    if collapsed {
                        icons::chevron_right(12.0, ink)
                    } else {
                        icons::chevron_down(12.0, ink)
                    },
                    16.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e.update(app, |v, cx| {
                            let key = (page, key.clone());
                            if !v.openpencil.collapsed_layers.remove(&key) {
                                v.openpencil.collapsed_layers.insert(key);
                            }
                            cx.notify();
                        })
                    },
                )
                .a11y_label(t(locale, "op.toggle_children")),
            );
        } else {
            row = row.child(div().w(16.0).flex_shrink_0());
        }
        row = row
            .child(layer_icon(
                node.node_type.as_str(),
                if selected { theme.kit.accent } else { ink },
            ))
            .child(
                div().flex_1().min_w(0.0).pl(3.0).overflow_hidden().child(
                    text(node.display_name())
                        .size(12.5)
                        .weight(if selected { 600 } else { 400 })
                        .color(if !node.visible {
                            theme.kit.text_muted
                        } else if selected {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                ),
            );
        if controls {
            let vis = entity.clone();
            let lock = entity.clone();
            let vis_id = id.clone();
            row = row
                .child(
                    icons::icon_button(
                        ("op-layer-vis", idx),
                        visibility_icon(node.visible, ink),
                        20.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            vis.update(app, |v, cx| {
                                v.studio_toggle_visible(&vis_id, cx);
                                cx.notify();
                            })
                        },
                    )
                    .a11y_label(t(locale, "op.visibility")),
                )
                .child(
                    icons::icon_button(
                        ("op-layer-lck", idx),
                        icons::lock(node.locked, 13.0, ink),
                        20.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            lock.update(app, |v, cx| {
                                v.studio_toggle_locked(&id, cx);
                                cx.notify();
                            })
                        },
                    )
                    .a11y_label(t(locale, "op.lock_layer")),
                );
        }
        rows = rows.child(row);
        idx += 1;
    }
    rows
}
