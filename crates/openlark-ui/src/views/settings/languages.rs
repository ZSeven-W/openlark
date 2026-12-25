use super::*;

pub(super) fn picker(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    width: f32,
) -> Div {
    let locale = view.admin_extras.locale;
    let kit = theme.kit;
    let expanded = view
        .admin_extras
        .settings
        .as_ref()
        .is_some_and(|s| s.language_open);
    let e = entity.clone();
    let menu = h_flex()
        .id("language-picker")
        .px(11.)
        .gap(12.)
        .h(32.)
        .rounded(7.)
        .border_1()
        .border_color(if expanded { kit.accent } else { kit.border })
        .items_center()
        .cursor_pointer()
        .hover(|s| s.bg(theme.hover_bg))
        .a11y_role(jian_ui::accesskit::Role::Button)
        .a11y_label(locale.display_name())
        .on_click(move |_, _, app| {
            e.update(app, |v, cx| {
                if let Some(s) = v.admin_extras.settings.as_mut() {
                    s.language_open = !s.language_open;
                    s.scroll_y = if s.language_open { 240. } else { 0. };
                }
                cx.notify()
            })
        })
        .child(
            text(locale.display_name())
                .size(13.)
                .weight(500)
                .color(kit.text_primary),
        )
        .child(icons::chevron_down(14., kit.text_secondary));
    let mut panel = v_flex().w_full().gap(10.).child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                text(t(locale, "settings.language"))
                    .size(14.)
                    .weight(550)
                    .color(kit.text_primary),
            )
            .child(menu),
    );
    if !expanded {
        return panel;
    }
    let mut grid = v_flex()
        .w_full()
        .gap(4.)
        .p(6.)
        .rounded(10.)
        .border_1()
        .border_color(kit.border);
    for row in Locale::ALL.chunks(if width < 420. { 2 } else { 3 }) {
        let mut options = h_flex().w_full().gap(4.);
        for &lang in row {
            let active = lang == locale;
            let e = entity.clone();
            options = options.child(
                h_flex()
                    .id(format!("language-{}", lang.code()))
                    .h(34.)
                    .px(9.)
                    .flex_1()
                    .min_w(0.)
                    .gap(4.)
                    .rounded(6.)
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .a11y_role(jian_ui::accesskit::Role::Button)
                    .a11y_label(lang.display_name())
                    .bg(if active {
                        theme.active_bg
                    } else {
                        theme.canvas_bg
                    })
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e.update(app, |v, cx| {
                            v.admin_extras.locale = lang;
                            if let Some(s) = v.admin_extras.settings.as_mut() {
                                s.language_open = false;
                                s.scroll_y = 0.;
                            }
                            cx.notify()
                        })
                    })
                    .child(
                        text(lang.display_name())
                            .size(12.5)
                            .weight(if active { 600 } else { 450 })
                            .color(if active { kit.accent } else { kit.text_primary }),
                    )
                    .when(active, |d| d.child(icons::check(13., kit.accent))),
            );
        }
        grid = grid.child(options)
    }
    panel = panel.child(grid);
    panel
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn version(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let l = view.admin_extras.locale;
    let kit = theme.kit;
    let caption = l.text("检查更新", "Check for updates");
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(6.)
        .child(
            h_flex()
                .items_center()
                .gap(9.)
                .child(icons::openlark_logo(23.))
                .child(
                    text("OpenLark")
                        .size(14.)
                        .weight(600)
                        .color(kit.text_primary),
                )
                .child(
                    text(concat!("v", env!("CARGO_PKG_VERSION")))
                        .size(12.)
                        .color(kit.text_muted),
                ),
        )
        .child(
            h_flex()
                .id("check-update")
                .h(31.)
                .px(7.)
                .gap(5.)
                .rounded(6.)
                .items_center()
                .a11y_role(jian_ui::accesskit::Role::Button)
                .a11y_label(caption)
                .cursor_pointer()
                .hover(|s| s.bg(theme.active_bg))
                .on_click(move |_, _, app| {
                    entity.update(app, |v, cx| {
                        v.web_action = Some("check-update");
                        v.push_toast(
                            l.text("正在检查更新…", "Checking for updates"),
                            ToastKind::Info,
                            cx,
                        );
                        cx.notify()
                    })
                })
                .child(text(caption).size(12.5).weight(500).color(kit.accent))
                .child(icons::chevron_right(13., kit.accent)),
        )
}
