use super::*;

pub(crate) fn tool_icon(tool: OpStudioTool, size: f32, color: Color) -> icons::SvgIcon {
    let d = match tool {
        OpStudioTool::Select => "M5 3L20 12L13 13L10 20Z",
        OpStudioTool::Frame => "M7 2V22M17 2V22M2 7H22M2 17H22",
        OpStudioTool::Rect => "M4 4H20V20H4Z",
        OpStudioTool::Ellipse => "M12 3C24 3 24 21 12 21C0 21 0 3 12 3Z",
        OpStudioTool::Line => "M4 20L20 4",
        OpStudioTool::Text => "M4 8V4H20V8M12 4V20M8 20H16",
        OpStudioTool::Hand => "M7 13V5C7 3 10 3 10 5V10V3C10 1 13 1 13 3V10V4C13 2 16 2 16 4V11V6C16 4 19 4 19 6V14C19 24 10 24 7 19L3 12C2 10 4 9 5 10Z",
    };
    icons::SvgIcon::new(
        size,
        vec![icons::IconLayer::Stroke {
            d,
            color,
            width: 1.8,
        }],
    )
}

pub(super) fn studio_chip(
    id: impl Into<ElementId>,
    label: &str,
    active: bool,
    touch: bool,
    theme: OpenLarkTheme,
    on_click: impl Fn(&mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .min_h(if touch { 44.0 } else { 26.0 })
        .px(if touch { 12.0 } else { 8.0 })
        .items_center()
        .justify_center()
        .rounded(5.0)
        .when(active, |d| d.bg(theme.active_bg))
        .cursor_pointer()
        .hover(|s| s.bg(theme.hover_bg))
        .on_click(move |_, _, app| on_click(app))
        .child(
            text(label.to_string())
                .size(if touch { 13.0 } else { 12.5 })
                .weight(if active { 600 } else { 400 })
                .color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.text_primary
                }),
        )
}

#[derive(Clone, Copy)]
pub(super) struct StudioLayout {
    pub compact: bool,
    pub phone: bool,
    pub short: bool,
    pub assistant: bool,
    pub assistant_w: f32,
    pub assistant_h: f32,
    pub fit_left: f32,
    pub inspector_width: f32,
}

impl StudioLayout {
    pub fn new(view: &OpenLarkAppView, profile: LayoutProfile) -> Self {
        let st = &view.openpencil;
        let width = profile.viewport_width - profile.safe_area.left - profile.safe_area.right;
        let compact = width < 890.0;
        let phone = profile.mode == LayoutMode::Compact;
        let inspector_width = if !compact && st.inspector_open {
            281.0
        } else {
            0.0
        };
        let scene_width = width
            - if !compact && !st.layers_hidden {
                241.0
            } else {
                0.0
            }
            - inspector_width;
        let height = profile.viewport_height
            - profile.safe_area.top
            - profile.safe_area.bottom
            - if phone { 53.0 } else { 45.0 };
        let short = height < 414.0;
        let assistant_w = if phone {
            (scene_width - 24.0).max(160.0)
        } else {
            (scene_width * 0.30).clamp(288.0, 350.0)
        };
        let room = height - if phone { 330.0 } else { 406.0 };
        let assistant = st
            .assistant_open
            .unwrap_or(scene_width >= 830.0 && room >= 252.0)
            && !st.template_menu_open
            && !st.import_modal_open;
        let assistant_h = room.clamp(248.0, 308.0).min((height - 24.0).max(124.0));
        let fit_left = if assistant && scene_width > 675.0 {
            assistant_w + 16.0
        } else if short {
            0.0
        } else if phone {
            56.0
        } else {
            42.0
        };
        Self {
            compact,
            phone,
            short,
            assistant,
            assistant_w,
            assistant_h,
            fit_left,
            inspector_width,
        }
    }
}

pub(super) fn stroke(d: &'static str, size: f32, color: Color) -> icons::SvgIcon {
    icons::SvgIcon::new(
        size,
        vec![icons::IconLayer::Stroke {
            d,
            color,
            width: 1.75,
        }],
    )
}

pub(super) fn braces(ink: Color) -> icons::SvgIcon {
    stroke("M9 3H8Q6 3 6 6V9Q6 12 3 12Q6 12 6 15V18Q6 21 9 21M15 3H16Q18 3 18 6V9Q18 12 21 12Q18 12 18 15V18Q18 21 15 21",16.0,ink)
}

fn separator(theme: OpenLarkTheme) -> Div {
    div().w(1.0).h(16.0).mx(4.0).bg(theme.kit.border)
}

pub(super) fn top_bar(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let st = &view.openpencil;
    let locale = view.admin_extras.locale;
    let layout = StudioLayout::new(view, profile);
    let phone = layout.phone;
    let dark = matches!(
        theme.kit.mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    );
    let ink = theme.kit.text_secondary;
    let icon_box = if phone { 36.0 } else { 30.0 };
    let left_inset = if view.titlebar_inset > 0.0 { 82.0 } else { 8.0 };
    let h = if phone { 52.0 } else { 44.0 };
    let layers = entity.clone();
    let files = entity.clone();
    let home = entity.clone();
    let toggle = entity.clone();
    let properties = entity.clone();
    let sync = entity.clone();
    let mut left = h_flex()
        .items_center()
        .gap(3.0)
        .flex_shrink_0()
        .child(
            icons::icon_button(
                if layout.compact {
                    "op-compact-left-btn"
                } else {
                    "op-layer-toggle"
                },
                stroke(
                    "M5 4H19Q21 4 21 6V18Q21 20 19 20H5Q3 20 3 18V6Q3 4 5 4ZM9 4V20",
                    17.0,
                    ink,
                ),
                if layout.compact { 44.0 } else { icon_box },
                theme.hover_bg,
                move |_, _, app| {
                    layers.update(app, |v, cx| {
                        if layout.compact {
                            v.openpencil.compact_left_drawer_open = true;
                            v.openpencil.compact_right_drawer_open = false;
                        } else {
                            v.openpencil.layers_hidden = !v.openpencil.layers_hidden;
                        }
                        cx.notify();
                    })
                },
            )
            .a11y_label(t(locale, "op.layers")),
        )
        .when(!phone, |d| d.child(separator(theme)))
        .child(
            h_flex()
                .id("op-top-more")
                .items_center()
                .justify_center()
                .gap(3.0)
                .px(6.0)
                .h(icon_box)
                .rounded(6.0)
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .a11y_role(jian_ui::accesskit::Role::Button)
                .a11y_label(t(locale, "op.file"))
                .on_click(move |_, _, app| {
                    files.update(app, |v, cx| {
                        v.show_editor_menu(EditorMenu::Studio);
                        cx.notify();
                    })
                })
                .child(stroke(
                    "M3 18V5Q3 4 4 4H10L12 7H19Q21 7 21 9V10M3 18L6 10H22L19 20H4Q3 20 3 18Z",
                    17.0,
                    ink,
                ))
                .when(!phone, |d| d.child(icons::chevron_down(12.0, ink))),
        );
    if !phone || st.linked_doc_block.is_none() {
        left = left.when(!phone, |d| d.child(separator(theme))).child(
            icons::icon_button(
                "op-workspace",
                icons::home(17.0, ink),
                icon_box,
                theme.hover_bg,
                move |_, _, app| {
                    home.update(app, |v, cx| {
                        v.mobile_drawer_open = true;
                        cx.notify();
                    })
                },
            )
            .a11y_label(t(locale, "shell.brand_sub")),
        );
    }
    let mut right = h_flex().items_center().gap(4.0).flex_shrink_0();
    if !phone {
        let ai = entity.clone();
        let export = entity.clone();
        right = right
            .child(
                h_flex()
                    .id("op-top-ai")
                    .gap(6.0)
                    .h(28.0)
                    .px(7.0)
                    .items_center()
                    .rounded(6.0)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        ai.update(app, |v, cx| {
                            v.openpencil.assistant_open = Some(!layout.assistant);
                            cx.notify();
                        })
                    })
                    .child(icons::sparkles(16.0, theme.kit.accent))
                    .when(profile.viewport_width >= 820.0, |d| {
                        d.child(
                            text(t(locale, "op.harness_short"))
                                .size(12.5)
                                .weight(500)
                                .color(ink),
                        )
                    }),
            )
            .child(separator(theme))
            .child(
                icons::icon_button(
                    "op-theme",
                    if dark {
                        icons::sun(17.0, ink)
                    } else {
                        icons::moon(17.0, ink)
                    },
                    icon_box,
                    theme.hover_bg,
                    move |_, _, app| {
                        toggle.update(app, |v, cx| {
                            v.theme_mode = match v.theme_mode {
                                ThemeMode::HighContrastLight => ThemeMode::HighContrastDark,
                                ThemeMode::HighContrastDark => ThemeMode::HighContrastLight,
                                ThemeMode::Light => ThemeMode::Dark,
                                ThemeMode::Dark => ThemeMode::Light,
                            };
                            cx.notify();
                        })
                    },
                )
                .a11y_label(t(locale, "doc.theme")),
            )
            .child(
                icons::icon_button(
                    "op-export-quick",
                    stroke("M12 3V15M7 10L12 15L17 10M4 14V20H20V14", 17.0, ink),
                    icon_box,
                    theme.hover_bg,
                    move |_, _, app| {
                        export.update(app, |v, cx| {
                            v.studio_export_svg(cx);
                            cx.notify();
                        })
                    },
                )
                .a11y_label(t(locale, "op.export_svg")),
            );
    }
    let props = st.inspector_open || st.compact_right_drawer_open;
    right = right.child(
        icons::icon_button(
            if layout.compact {
                "op-compact-right-btn"
            } else {
                "op-inspector-toggle"
            },
            stroke(
                "M5 4H19Q21 4 21 6V18Q21 20 19 20H5Q3 20 3 18V6Q3 4 5 4ZM15 4V20",
                17.0,
                if props { theme.kit.accent } else { ink },
            ),
            icon_box,
            theme.hover_bg,
            move |_, _, app| {
                properties.update(app, |v, cx| {
                    if layout.compact {
                        v.openpencil.compact_right_drawer_open = true;
                        v.openpencil.compact_left_drawer_open = false;
                    } else {
                        v.openpencil.inspector_open = !v.openpencil.inspector_open;
                    }
                    cx.notify();
                })
            },
        )
        .when(props, |d| d.bg(theme.active_bg))
        .a11y_label(t(locale, "op.properties")),
    );
    if st.linked_doc_block.is_some() {
        right = right.when(!phone, |d| d.child(separator(theme))).child(
            h_flex()
                .id("op-top-sync-doc")
                .h(30.0)
                .px(if phone { 8.0 } else { 12.0 })
                .gap(5.0)
                .items_center()
                .justify_center()
                .rounded(6.0)
                .bg(theme.kit.accent)
                .cursor_pointer()
                .hover(|s| s.bg(theme.kit.accent_hover))
                .a11y_role(jian_ui::accesskit::Role::Button)
                .a11y_label(t(locale, "op.sync_to_doc"))
                .on_click(move |_, _, app| {
                    sync.update(app, |v, cx| {
                        v.studio_sync_and_return_to_doc(cx);
                        cx.notify();
                    })
                })
                .when(!phone, |d| {
                    d.child(stroke(
                        "M10 5L3 12L10 19M3 12H15Q20 12 20 17V20",
                        15.0,
                        Color::WHITE,
                    ))
                })
                .child(
                    text(t(locale, if phone { "op.back" } else { "op.sync_to_doc" }))
                        .size(12.5)
                        .weight(500)
                        .color(Color::WHITE),
                ),
        );
    }
    let title = if st.doc.name.trim().is_empty() {
        "OpenPencil"
    } else {
        &st.doc.name
    };
    let center = h_flex()
        .id("op-title")
        .items_center()
        .justify_center()
        .min_w(0.0)
        .gap(7.0)
        .overflow_hidden()
        .when(!phone, |d| d.child(icons::design(16.0, theme.kit.accent)))
        .child(
            text(title)
                .size(13.5)
                .weight(600)
                .color(theme.kit.text_primary),
        );
    let bar = h_flex()
        .id("op-studio-topbar")
        .relative()
        .w_full()
        .h(h)
        .flex_shrink_0()
        .pl(left_inset)
        .pr(10.0)
        .items_center()
        .gap(6.0)
        .bg(theme.canvas_bg);
    if profile.viewport_width >= 850.0 {
        let side = if st.linked_doc_block.is_some() {
            305.0
        } else {
            222.0
        };
        bar.justify_between()
            .child(left)
            .child(right)
            .child(center.absolute().left(side).right(side).top(0.0).h(h))
    } else {
        bar.child(left).child(center.flex_1()).child(right)
    }
}

pub(super) fn floating(theme: OpenLarkTheme) -> Div {
    div()
        .absolute()
        .block_mouse()
        .rounded(12.0)
        .border_1()
        .border_color(theme.kit.border)
        .bg(theme.canvas_bg)
        .shadow(jian_ui::BoxShadow {
            color: Color::rgba_u8(31, 35, 41, 0.08),
            offset_x: 0.0,
            offset_y: 3.0,
            blur_radius: 12.0,
            spread_radius: 0.0,
        })
}

pub(super) fn tool_dock(
    view: &OpenLarkAppView,
    layout: StudioLayout,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
) -> Div {
    let locale = view.admin_extras.locale;
    let st = &view.openpencil;
    let horizontal = layout.short;
    let size = if layout.phone { 44.0 } else { 32.0 };
    let ink = theme.kit.text_secondary;
    let mut items = if horizontal { h_flex() } else { v_flex() };
    items = items.gap(4.0).items_center().p(5.0);
    use OpStudioTool::*;
    for tool in [Select, st.shape_tool, Text, Frame, Hand] {
        let active = st.active_tool == tool;
        let e = entity.clone();
        let idx = OpStudioTool::ALL.iter().position(|&t| t == tool).unwrap();
        let shape = matches!(tool, Rect | Ellipse | Line);
        let mut item = icons::icon_button(
            ("op-tool-btn", idx),
            tool_icon(tool, 18.0, if active { Color::WHITE } else { ink }),
            size,
            if active {
                theme.kit.accent_hover
            } else {
                theme.hover_bg
            },
            move |_, win, app| {
                win.blur();
                e.update(app, |v, cx| {
                    if shape && v.openpencil.active_tool == tool {
                        v.show_editor_menu(EditorMenu::Shapes);
                    } else {
                        v.openpencil.active_tool = tool;
                    }
                    cx.notify();
                });
            },
        )
        .a11y_label(tool.label())
        .when(active, |d| d.bg(theme.kit.accent));
        if window.is_element_hovered(&("op-tool-btn", idx).into())
            && !layout.phone
            && view.editor_menu.is_none()
        {
            if let Some(r) = window.element_bounds(&("op-tool-btn", idx).into()) {
                item = item.child(
                    Tooltip::new(
                        "op-tool-hint",
                        true,
                        tool.label(),
                        Point2D::new(r.origin.x + r.size.x + 12.0, r.origin.y + 2.0),
                    )
                    .theme(theme.kit),
                );
            }
        }
        if shape {
            let pick = entity.clone();
            let btn = icons::icon_button(
                "op-shapes",
                icons::chevron_down(12.0, ink),
                14.0,
                theme.hover_bg,
                move |_, _, app| {
                    pick.update(app, |v, cx| {
                        v.show_editor_menu(EditorMenu::Shapes);
                        cx.notify();
                    })
                },
            )
            .w(if horizontal { 16.0 } else { size })
            .h(if horizontal { size } else { 14.0 })
            .a11y_label(t(locale, "op.shapes"));
            items = items.child(
                (if horizontal { h_flex() } else { v_flex() })
                    .items_center()
                    .child(item)
                    .child(btn),
            );
        } else {
            items = items.child(item);
        }
    }
    let divider = || {
        if horizontal {
            div().w(1.0).h(20.0).mx(3.0).bg(theme.kit.border)
        } else {
            div().w(22.0).h(1.0).my(3.0).bg(theme.kit.border)
        }
    };
    if !layout.phone {
        items = items.child(divider());
        for redo in [false, true] {
            let enabled = if redo {
                !st.redo_stack.is_empty()
            } else {
                !st.undo_stack.is_empty()
            };
            let e = entity.clone();
            items = items.child(
                icons::icon_button(
                    if redo { "op-top-redo" } else { "op-top-undo" },
                    icons::undo(
                        redo,
                        17.0,
                        if enabled {
                            ink
                        } else {
                            theme.kit.border_strong
                        },
                    ),
                    size,
                    theme.hover_bg,
                    move |_, _, app| {
                        e.update(app, |v, cx| {
                            if redo {
                                v.studio_redo(cx);
                            } else {
                                v.studio_undo(cx);
                            }
                            cx.notify();
                        })
                    },
                )
                .a11y_label(t(locale, if redo { "doc.redo" } else { "doc.undo" }))
                .when(!enabled, |d| d.cursor(CursorStyle::NotAllowed)),
            );
        }
        let vars = entity.clone();
        let active = st.variables_open && !st.layers_hidden;
        items = items
            .child(divider())
            .child(
                icons::icon_button(
                    "op-dock-variables",
                    braces(if active { theme.kit.accent } else { ink }),
                    size,
                    theme.hover_bg,
                    move |_, _, app| {
                        vars.update(app, |v, cx| {
                            let state = &mut v.openpencil;
                            state.variables_open = !active;
                            state.layers_hidden = false;
                            state.compact_left_drawer_open = layout.compact;
                            state.layer_scroll_y = 0.0;
                            cx.notify();
                        })
                    },
                )
                .a11y_label(t(locale, "op.variables"))
                .when(active, |d| d.bg(theme.active_bg)),
            )
            .child(
                icons::icon_button(
                    "op-dock-ai",
                    icons::sparkles(
                        17.0,
                        if layout.assistant {
                            theme.kit.accent
                        } else {
                            ink
                        },
                    ),
                    size,
                    theme.hover_bg,
                    move |_, _, app| {
                        entity.update(app, |v, cx| {
                            v.openpencil.assistant_open = Some(!layout.assistant);
                            cx.notify();
                        })
                    },
                )
                .a11y_label(t(locale, "op.harness_short")),
            );
    }
    floating(theme)
        .id("op-studio-tool-dock")
        .left(12.0)
        .top(12.0)
        .child(items)
}

pub(super) fn zoom_bar(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let st = &view.openpencil;
    let ink = theme.kit.text_secondary;
    let zoom = if st.auto_fit {
        get_canvas_geometry(STUDIO_CANVAS_KEY).map_or(st.zoom, |(_, tr)| tr.zoom)
    } else {
        st.zoom
    };
    let locale = view.admin_extras.locale;
    let fit = entity.clone();
    let out = entity.clone();
    let reset = entity.clone();
    let controls = h_flex()
        .px(5.0)
        .h(32.0)
        .items_center()
        .gap(1.0)
        .child(
            icons::icon_button(
                "op-zoom-fit",
                stroke("M3 9V4H9M15 4H21V9M21 15V20H15M9 20H3V15", 16.0, ink),
                26.0,
                theme.hover_bg,
                move |_, _, app| {
                    fit.update(app, |v, cx| {
                        v.studio_fit_canvas();
                        cx.notify();
                    })
                },
            )
            .a11y_label(t(locale, "op.fit")),
        )
        .child(
            icons::icon_button(
                "op-zoom-out",
                stroke("M5 12H19", 16.0, ink),
                24.0,
                theme.hover_bg,
                move |_, _, app| {
                    out.update(app, |v, cx| {
                        v.openpencil.zoom_by(1.0 / 1.15);
                        cx.notify();
                    })
                },
            )
            .a11y_label(t(locale, "op.zoom_out")),
        )
        .child(
            h_flex()
                .id("op-zoom-actual")
                .w(44.0)
                .h(24.0)
                .rounded(4.0)
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .items_center()
                .justify_center()
                .on_click(move |_, _, app| {
                    reset.update(app, |v, cx| {
                        v.openpencil.zoom_by(1.0 / zoom.max(0.001));
                        cx.notify();
                    })
                })
                .child(
                    text(format!("{:.0}%", zoom * 100.0))
                        .weight(500)
                        .size(12.0)
                        .color(theme.kit.text_primary),
                ),
        )
        .child(
            icons::icon_button(
                "op-zoom-in",
                icons::add(15.0, ink),
                24.0,
                theme.hover_bg,
                move |_, _, app| {
                    entity.update(app, |v, cx| {
                        v.openpencil.zoom_by(1.15);
                        cx.notify();
                    })
                },
            )
            .a11y_label(t(locale, "op.zoom_in")),
        );
    floating(theme)
        .id("op-studio-status-bar")
        .bottom(14.0)
        .right(14.0)
        .rounded(18.0)
        .child(controls)
}
