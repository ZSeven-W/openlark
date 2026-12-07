use super::*;

pub fn render_openpencil_studio_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &mut Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let dark = matches!(
        theme.kit.mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    );
    let layout = chrome::StudioLayout::new(view, profile);
    let compact = layout.compact;
    let locale = view.admin_extras.locale;
    let st = &view.openpencil;
    let page_idx = st.active_page();
    let resolved_nodes = compute_scene_rects(&st.doc, page_idx);

    let keys = entity.clone();
    let mut root = v_flex()
        .id("openpencil-studio-root")
        .on_key_down(move |ev, win, app| {
            let key = ev.keystroke.key.as_str();
            if !ev.keystroke.modifiers.is_empty() || win.focused().is_some() {
                return false;
            }
            let tool = match key {
                "v" => OpStudioTool::Select,
                "r" => OpStudioTool::Rect,
                "o" => OpStudioTool::Ellipse,
                "l" => OpStudioTool::Line,
                "f" => OpStudioTool::Frame,
                "t" => OpStudioTool::Text,
                "h" => OpStudioTool::Hand,
                _ => return false,
            };
            keys.update(app, |v, cx| {
                if v.editor_menu.is_some()
                    || v.mobile_drawer_open
                    || v.admin_extras.settings.is_some()
                {
                    return false;
                }
                v.openpencil.active_tool = tool;
                if matches!(
                    tool,
                    OpStudioTool::Rect | OpStudioTool::Ellipse | OpStudioTool::Line
                ) {
                    v.openpencil.shape_tool = tool;
                }
                cx.notify();
                true
            })
        })
        .size_full()
        .overflow_hidden()
        .bg(theme.kit.background)
        .child(chrome::top_bar(view, profile, theme, entity.clone()))
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    // Optional Template Menu Strip
    if st.template_menu_open {
        let mut tpl_bar = h_flex()
            .id("op-studio-tpl-bar")
            .w_full()
            .px(12.0)
            .py(7.0)
            .gap(6.0)
            .flex_wrap()
            .items_center()
            .bg(theme.sidebar_bg)
            .child(
                text(format!("{}:", t(locale, "op.new_from_template")))
                    .size(11.5)
                    .weight(600)
                    .color(theme.kit.text_secondary),
            );
        for (ti, choice) in ALL_TEMPLATE_CHOICES.iter().copied().enumerate() {
            let e_new = entity.clone();
            tpl_bar = tpl_bar.child(studio_chip(
                ("op-studio-tpl", ti),
                template_label(choice, locale),
                false,
                compact,
                theme,
                move |app| {
                    e_new.update(app, |this, tcx| {
                        this.studio_new_from_template(choice, tcx);
                        tcx.notify();
                    });
                },
            ));
        }
        root = root
            .child(tpl_bar)
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    // Optional Import .op Bar
    if st.import_modal_open {
        let e_imp = entity.clone();
        let e_cancel = entity.clone();
        let imp_in = st.import_input.clone();
        root = root
            .child(
                h_flex()
                    .id("op-studio-import-bar")
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .gap(8.0)
                    .items_center()
                    .bg(theme.sidebar_bg)
                    .child(
                        text(t(locale, "op.import_op"))
                            .size(12.0)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new("op-studio-imp-in", imp_in.clone()).theme(theme.kit)),
                    )
                    .child(
                        Button::new("op-studio-imp-ok", t(locale, "op.import"))
                            .primary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                let raw = imp_in.read(app).value().to_string();
                                e_imp.update(app, |this, tcx| {
                                    if let Err(err) = this.studio_import_op(&raw, tcx) {
                                        this.push_toast(&err, ToastKind::Error, tcx);
                                    }
                                    tcx.notify();
                                });
                            }),
                    )
                    .child(studio_chip(
                        "op-studio-imp-close",
                        t(locale, "common.cancel"),
                        false,
                        compact,
                        theme,
                        move |app| {
                            e_cancel.update(app, |this, tcx| {
                                this.openpencil.import_modal_open = false;
                                tcx.notify();
                            });
                        },
                    )),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    let center = canvas::render(
        view,
        &resolved_nodes,
        dark,
        layout,
        theme,
        entity.clone(),
        window,
    );

    if compact {
        let e_l_dismiss = entity.clone();
        let e_r_dismiss = entity.clone();
        let left_sheet = Sheet::new(
            "op-compact-left-sheet",
            st.compact_left_drawer_open,
            t(locale, "op.left_panels"),
        )
        .side(SheetSide::Left)
        .extent(268.0)
        .theme(theme.kit)
        .content(layers::render(view, theme, entity.clone(), window))
        .on_dismiss(move |_, app| {
            e_l_dismiss.update(app, |this, tcx| {
                this.openpencil.compact_left_drawer_open = false;
                tcx.notify();
            });
        });

        let right_sheet = Sheet::new(
            "op-compact-right-sheet",
            st.compact_right_drawer_open,
            t(locale, "op.right_panels"),
        )
        .side(SheetSide::Right)
        .extent(308.0)
        .theme(theme.kit)
        .content(inspector::render(
            view,
            &resolved_nodes,
            theme,
            entity.clone(),
        ))
        .on_dismiss(move |_, app| {
            e_r_dismiss.update(app, |this, tcx| {
                this.openpencil.compact_right_drawer_open = false;
                tcx.notify();
            });
        });

        root = root.child(
            div()
                .id("op-studio-compact-body")
                .relative()
                .w_full()
                .flex_1()
                .overflow_hidden()
                .child(center)
                .child(left_sheet)
                .child(right_sheet),
        );
    } else {
        let body = h_flex()
            .id("op-studio-body")
            .w_full()
            .flex_1()
            .min_h(0.0)
            .overflow_hidden()
            .when(!st.layers_hidden, |d| {
                d.child(layers::render(view, theme, entity.clone(), window))
                    .child(div().w(1.0).h_full().bg(theme.kit.border))
            })
            .child(center)
            .when(st.inspector_open, |d| {
                d.child(div().w(1.0).h_full().bg(theme.kit.border))
                    .child(inspector::render(view, &resolved_nodes, theme, entity))
            });
        root = root.child(body);
    }

    root
}
