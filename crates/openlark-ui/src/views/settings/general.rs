use super::*;

pub(super) fn render(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    width: f32,
    compact_settings: bool,
) -> Div {
    let locale = view.admin_extras.locale;
    let dark = matches!(
        view.theme_mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    );
    let contrast = matches!(
        view.theme_mode,
        ThemeMode::HighContrastLight | ThemeMode::HighContrastDark
    );
    let mut themes = h_flex().w_full().gap(14.0);
    for night in [false, true] {
        let active = night == dark;
        let mode = match (night, contrast) {
            (false, false) => ThemeMode::Light,
            (true, false) => ThemeMode::Dark,
            (false, true) => ThemeMode::HighContrastLight,
            (true, true) => ThemeMode::HighContrastDark,
        };
        let sample = OpenLarkTheme::resolve(mode, Density::Compact);
        let e = entity.clone();
        let mut side = v_flex()
            .w(52.0)
            .h_full()
            .p(6.0)
            .gap(6.0)
            .bg(sample.sidebar_bg);
        let mut body = v_flex().flex_1().p(10.0).gap(7.0).bg(sample.canvas_bg);
        side = side
            .child(div().w(13.0).h(13.0).rounded(7.0).bg(sample.kit.accent))
            .child(div().w_full().h(10.0).rounded(2.0).bg(sample.active_bg));
        for w in [31.0, 35.0, 23.0] {
            side = side.child(div().w(w).h(3.0).rounded(2.0).bg(sample.kit.border_strong));
        }
        let available = ((width - 14.0) * 0.5 - 76.0).max(20.0);
        body = body.child(
            div()
                .w(available * 0.45)
                .h(8.0)
                .rounded(3.0)
                .bg(sample.kit.text_secondary),
        );
        for k in [0.95, 0.81, 0.88] {
            body = body.child(
                div()
                    .w(available * k)
                    .h(4.0)
                    .rounded(2.0)
                    .bg(sample.kit.border),
            );
        }
        body = body.child(
            div()
                .w(available * 0.30)
                .h(12.0)
                .rounded(3.0)
                .bg(sample.kit.accent),
        );
        themes = themes.child(
            v_flex()
                .id(if night {
                    "settings-dark"
                } else {
                    "settings-light"
                })
                .flex_1()
                .gap(8.0)
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e.update(app, |v, c| {
                        v.theme_mode = mode;
                        c.notify();
                    })
                })
                .child(
                    h_flex()
                        .w_full()
                        .h(95.0)
                        .rounded(9.0)
                        .overflow_hidden()
                        .border_1()
                        .border_color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.border
                        })
                        .child(side)
                        .child(body),
                )
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .child(
                            div()
                                .w(14.0)
                                .h(14.0)
                                .rounded(7.0)
                                .border_1()
                                .p(2.0)
                                .border_color(if active {
                                    theme.kit.accent
                                } else {
                                    theme.kit.border_strong
                                })
                                .when(active, |d| {
                                    d.child(div().size_full().rounded(5.0).bg(theme.kit.accent))
                                }),
                        )
                        .child(
                            text(t(
                                locale,
                                if night {
                                    "settings.dark"
                                } else {
                                    "settings.light"
                                },
                            ))
                            .size(13.0)
                            .color(theme.kit.text_primary),
                        ),
                ),
        );
    }
    let mut languages = h_flex().w_full().gap(6.0).items_center();
    for lang in [Locale::ZhCn, Locale::EnUs] {
        let e = entity.clone();
        let active = lang == locale;
        languages = languages.child(
            h_flex()
                .id(if lang == Locale::ZhCn {
                    "settings-zh"
                } else {
                    "settings-en"
                })
                .h(34.0)
                .px(14.0)
                .items_center()
                .gap(6.0)
                .rounded(6.0)
                .cursor_pointer()
                .bg(if active {
                    theme.active_bg
                } else {
                    theme.sidebar_bg
                })
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.admin_extras.locale = lang;
                        cx.notify();
                    })
                })
                .child(
                    text(lang.display_name())
                        .size(13.0)
                        .weight(500)
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                )
                .when(active, |d| d.child(icons::check(14.0, theme.kit.accent))),
        );
    }
    let toggle = h_flex()
        .id("settings-contrast")
        .w(36.0)
        .h(21.0)
        .p(3.0)
        .rounded(11.0)
        .items_center()
        .bg(if contrast {
            theme.kit.accent
        } else {
            theme.kit.border_strong
        })
        .cursor_pointer()
        .a11y_role(jian_ui::accesskit::Role::Switch)
        .a11y_label(t(locale, "settings.contrast"))
        .when(contrast, |d| d.justify_end())
        .on_click(move |_, _, app| {
            entity.update(app, |v, cx| {
                v.theme_mode = match v.theme_mode {
                    ThemeMode::Light => ThemeMode::HighContrastLight,
                    ThemeMode::HighContrastLight => ThemeMode::Light,
                    ThemeMode::Dark => ThemeMode::HighContrastDark,
                    ThemeMode::HighContrastDark => ThemeMode::Dark,
                };
                cx.notify();
            })
        })
        .child(div().w(15.0).h(15.0).rounded(8.0).bg(Color::WHITE));
    v_flex()
        .id("settings-general")
        .w_full()
        .gap(16.0)
        .when(compact_settings && view.web_storage && cfg!(target_arch = "wasm32"), |d| {
            d.child(div().id("web-cloud-controls").w_full().h(146.0).flex_shrink_0())
        })
        .child(
            text(t(locale, "settings.appearance"))
                .size(14.0)
                .weight(600)
                .color(theme.kit.text_primary),
        )
        .child(themes)
        .child(
            h_flex()
                .w_full()
                .py(6.0)
                .items_center()
                .justify_between()
                .child(
                    text(t(locale, "settings.contrast"))
                        .size(14.0)
                        .color(theme.kit.text_primary),
                )
                .child(toggle),
        )
        .child(div().w_full().h(1.0).my(5.0).bg(theme.kit.border))
        .child(
            text(t(locale, "settings.language"))
                .size(14.0)
                .weight(600)
                .color(theme.kit.text_primary),
        )
        .child(languages)
}

pub(super) fn connection(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let l = view.admin_extras.locale;
    if view.web_storage {
        return v_flex().id("settings-connection").w_full().gap(14.0)
            .child(text(t(l, "common.connected")).size(14.0).color(theme.kit.success))
            .child(text(t(l, "settings.server_url")).size(13.5).color(theme.kit.text_primary))
            .child(div().p(12.0).rounded(8.0).bg(theme.sidebar_bg)
                .child(text(view.server_url.clone()).size(14.0).color(theme.kit.text_primary)));
    }
    let input = view.server_url_input.clone();
    let focus = input.clone();
    let status = t(
        l,
        if view.server_connected {
            "common.connected"
        } else {
            "common.local_mode"
        },
    );
    v_flex()
        .id("settings-connection")
        .w_full()
        .gap(14.0)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(8.0)
                .p(14.0)
                .bg(theme.sidebar_bg)
                .rounded(8.0)
                .child(icons::cloud_check(18.0, theme.kit.text_secondary))
                .child(
                    text(status)
                        .size(14.0)
                        .weight(500)
                        .color(theme.kit.text_primary),
                ),
        )
        .child(
            text(t(l, "settings.server_url"))
                .size(13.5)
                .weight(500)
                .color(theme.kit.text_primary),
        )
        .child(
            div()
                .w_full()
                .on_key_down(move |ev, win, app| {
                    if ev.keystroke.key != "enter"
                        || !win.is_focused(focus.read(app).focus_handle())
                    {
                        return false;
                    }
                    let url = focus.read(app).value().to_owned();
                    entity.update(app, |v, cx| {
                        v.connect_server(&url, cx);
                        cx.notify();
                    });
                    true
                })
                .child(
                    Input::new("srv-url-input", input)
                        .label(t(l, "settings.server_url"))
                        .theme(theme.kit),
                ),
        )
}
