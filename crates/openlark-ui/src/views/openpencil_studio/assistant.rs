//! Floating design prompt, independent of the property inspector.
use super::*;

pub(super) fn render(
    view: &OpenLarkAppView,
    layout: chrome::StudioLayout,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let ink = theme.kit.text_secondary;
    let prompt = view.openpencil.harness_prompt_input.clone();
    let toggle = entity.clone();
    let surface = chrome::floating(theme)
        .id("op-studio-harness-box")
        .left(12.0)
        .bottom(12.0);
    if !layout.assistant {
        return surface
            .rounded(18.0)
            .cursor_pointer()
            .on_click(move |_, _, app| {
                toggle.update(app, |v, cx| {
                    v.openpencil.import_modal_open = false;
                    v.openpencil.template_menu_open = false;
                    v.openpencil.assistant_open = Some(true);
                    cx.notify();
                })
            })
            .child(
                h_flex()
                    .h(34.0)
                    .px(12.0)
                    .gap(6.0)
                    .items_center()
                    .child(icons::sparkles(16.0, theme.kit.accent))
                    .child(
                        text(t(locale, "op.harness_short"))
                            .size(12.5)
                            .weight(500)
                            .color(theme.kit.text_primary),
                    ),
            );
    }
    let cfg = entity.clone();
    let header = h_flex()
        .w_full()
        .h(40.0)
        .px(10.0)
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .gap(6.0)
                .items_center()
                .child(icons::sparkles(16.0, theme.kit.accent))
                .child(
                    text(t(locale, "op.harness_short"))
                        .size(13.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                ),
        )
        .child(
            h_flex()
                .gap(3.0)
                .items_center()
                .child(
                    icons::icon_button(
                        "op-studio-harness-cfg-link",
                        icons::settings(15.0, ink),
                        24.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            cfg.update(app, |v, cx| {
                                v.open_settings(crate::views::settings::SettingsPage::AiDesign, cx);
                                cx.notify();
                            })
                        },
                    )
                    .a11y_label(t(locale, "op.harness_title")),
                )
                .child(
                    icons::icon_button(
                        "op-assistant-min",
                        icons::chevron_down(15.0, ink),
                        24.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            toggle.update(app, |v, cx| {
                                v.openpencil.assistant_open = Some(false);
                                cx.notify();
                            })
                        },
                    )
                    .a11y_label(t(locale, "common.close")),
                ),
        );
    let mut suggestions = v_flex()
        .w_full()
        .flex_1()
        .min_h(0.0)
        .px(12.0)
        .pt(12.0)
        .gap(7.0)
        .overflow_hidden();
    let n = if layout.assistant_h > 288.0 {
        3
    } else if layout.assistant_h >= 246.0 {
        2
    } else {
        0
    };
    if n > 0 {
        suggestions = suggestions.child(text(t(locale, "op.try_prompt")).size(12.0).color(ink));
    }
    for (i, key) in [
        "op.prompt_mobile",
        "op.prompt_dashboard",
        "op.prompt_diagram",
    ]
    .into_iter()
    .take(n)
    .enumerate()
    {
        let input = prompt.clone();
        let suggestion = t(locale, key);
        suggestions = suggestions.child(
            h_flex()
                .id(("op-suggestion", i))
                .w_full()
                .h(34.0)
                .px(10.0)
                .items_center()
                .justify_between()
                .rounded(7.0)
                .bg(theme.sidebar_bg)
                .cursor_pointer()
                .hover(|s| s.bg(theme.active_bg))
                .on_click(move |_, win, app| {
                    input.update(app, |state, cx| {
                        state.set_value(suggestion);
                        win.focus(state.focus_handle());
                        cx.notify();
                    })
                })
                .child(text(suggestion).size(12.5).color(theme.kit.text_primary))
                .child(icons::chevron_right(13.0, theme.kit.text_muted)),
        );
    }
    let mut field = theme.kit;
    field.density = Density::Default;
    field.border = theme.canvas_bg;
    field.surface = theme.canvas_bg;
    let run = entity.clone();
    let input = prompt.clone();
    let provider = if view.openpencil.design_request.is_some() {
        t(locale, "settings.running").to_string()
    } else if view.openpencil.harness.ready() {
        format!(
            "{} · {}",
            view.openpencil.harness.display_name, view.openpencil.harness.model
        )
    } else {
        t(locale, "settings.offline").to_string()
    };
    let composer = v_flex()
        .w_full()
        .px(8.0)
        .py(6.0)
        .gap(3.0)
        .child(Input::new("op-studio-harness-prompt", prompt).theme(field))
        .child(
            h_flex()
                .w_full()
                .px(4.0)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .items_center()
                        .flex_1()
                        .min_w(0.0)
                        .overflow_hidden()
                        .gap(5.0)
                        .child(icons::design(14.0, ink))
                        .child(text(provider).size(11.5).weight(500).color(ink)),
                )
                .child(
                    icons::icon_button(
                        "op-studio-harness-run",
                        chrome::stroke("M12 20V4M5 11L12 4L19 11", 16.0, Color::WHITE),
                        28.0,
                        theme.kit.accent_hover,
                        move |_, win, app| {
                            let p = input.read(app).value().trim().to_owned();
                            if p.is_empty() {
                                win.focus(input.read(app).focus_handle());
                                return;
                            }
                            run.update(app, |v, cx| {
                                v.studio_generate_with_builtin_harness(&p, cx);
                                cx.notify();
                            });
                        },
                    )
                    .bg(theme.kit.accent)
                    .rounded(14.0)
                    .a11y_label(t(locale, "op.harness_generate")),
                ),
        );
    surface
        .w(layout.assistant_w)
        .h(layout.assistant_h)
        .overflow_hidden()
        .child(
            v_flex()
                .size_full()
                .child(header)
                .child(div().w_full().h(1.0).bg(theme.kit.border))
                .child(suggestions)
                .child(div().w_full().h(1.0).bg(theme.kit.border))
                .child(composer),
        )
}
