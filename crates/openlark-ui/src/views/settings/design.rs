use super::*;
use crate::caret_text::CaretTextLine;
use crate::views::op_harness::presets::{
    builtin_agent_preset, BuiltinAgentKind, BuiltinAgentPresetKey, BUILTIN_AGENT_PRESETS,
};
use crate::views::openpencil_embed::BuiltinHarnessConfig;
use jian_ui::Modifiers;

#[derive(Debug, Clone)]
pub(super) struct DesignDraft {
    preset: BuiltinAgentPresetKey,
    kind: BuiltinAgentKind,
    name: Entity<InputState>,
    pub(super) endpoint: Entity<InputState>,
    pub(super) model: Entity<InputState>,
    pub(super) key: Entity<InputState>,
    pub(super) picking: bool,
    provider_scroll: f32,
    pub(super) reveal: bool,
    pub(super) for_import: bool,
}

impl DesignDraft {
    pub(super) fn new(cfg: &BuiltinHarnessConfig, cx: &mut Context<OpenLarkAppView>) -> Self {
        Self {
            preset: cfg.preset,
            kind: cfg.kind,
            name: cx.new_entity(|_| InputState::new(cfg.display_name.clone())),
            endpoint: cx.new_entity(|_| {
                InputState::new(cfg.api_base_url.clone()).with_placeholder("https://…/v1")
            }),
            model: cx
                .new_entity(|_| InputState::new(cfg.model.clone()).with_placeholder("Model ID")),
            key: cx.new_entity(|_| InputState::new(cfg.api_key.clone())),
            picking: false,
            provider_scroll: 0.0,
            reveal: false,
            for_import: false,
        }
    }

    fn choose(&mut self, preset: BuiltinAgentPresetKey, kind: BuiltinAgentKind, app: &mut App) {
        self.picking = false;
        if self.preset == preset && self.kind == kind {
            return;
        }
        let source = builtin_agent_preset(preset);
        if preset != BuiltinAgentPresetKey::Custom || self.preset != preset {
            let endpoint = source.base_url_for_kind(kind).unwrap_or_default();
            self.endpoint.update(app, |s, c| {
                s.set_value(endpoint);
                c.notify();
            });
        }
        if self.preset != preset {
            self.name.update(app, |s, c| {
                s.set_value(source.display_name);
                c.notify();
            });
            self.model.update(app, |s, c| {
                s.set_value(if preset == BuiltinAgentPresetKey::Custom {
                    ""
                } else {
                    source.model
                });
                c.notify();
            });
        }
        self.key.update(app, |s, c| {
            s.set_value("");
            c.notify();
        });
        self.preset = preset;
        self.kind = kind;
        self.reveal = false;
    }

    pub(super) fn is_valid(&self, cx: &Context<OpenLarkAppView>) -> bool {
        let endpoint = cx.read_entity(&self.endpoint).value().trim();
        let model = cx.read_entity(&self.model).value().trim();
        !model.is_empty() && !endpoint.is_empty()
    }

    pub(super) fn commit(self, v: &mut OpenLarkAppView, cx: &mut Context<OpenLarkAppView>) {
        let name = cx.read_entity(&self.name).value().trim();
        let config = &mut v.openpencil.harness;
        config.display_name = if name.is_empty() {
            builtin_agent_preset(self.preset).display_name.into()
        } else {
            name.into()
        };
        config.preset = self.preset;
        config.kind = self.kind;
        let sys = config.system_prompt.clone();
        v.studio_save_harness_config(
            cx.read_entity(&self.endpoint).value().to_owned(),
            cx.read_entity(&self.model).value().to_owned(),
            cx.read_entity(&self.key).value().to_owned(),
            sys,
            cx,
        );
    }
}

fn edit(entity: &Entity<OpenLarkAppView>, app: &mut App, change: impl FnOnce(&mut DesignDraft)) {
    entity.update(app, |v, cx| {
        if let Some(draft) = v
            .admin_extras
            .settings
            .as_mut()
            .and_then(|s| match s.page {SettingsPage::Knowledge=>s.knowledge.as_mut(),SettingsPage::Account=>s.migration.as_mut(),_=>s.design.as_mut()})
        {
            change(draft);
            cx.notify();
        }
    });
}

fn label(name: &'static str, theme: OpenLarkTheme) -> Div {
    div().child(
        text(name)
            .size(13.0)
            .weight(500)
            .color(theme.kit.text_primary),
    )
}

fn section(name: &'static str, theme: OpenLarkTheme) -> Div {
    div().child(
        text(name)
            .size(15.0)
            .weight(600)
            .color(theme.kit.text_primary),
    )
}

pub(super) fn key_field(
    draft: &DesignDraft,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    win: &Window,
    cx: &Context<OpenLarkAppView>,
) -> Div {
    let password = draft.for_import;
    let input = cx.read_entity(&draft.key);
    let handle = input.focus_handle().clone();
    let focused = win.is_focused(&handle);
    let control = draft.key.clone();
    let (_, cursor) = input.selection_utf16();
    let caret = &input.value()[..jian_platform::utf16_to_byte_offset(input.value(), cursor)];
    let (value, pos) = if draft.reveal {
        (input.value().to_owned(), caret.len())
    } else {
        (
            "•".repeat(input.value().chars().count()),
            "•".len() * caret.chars().count(),
        )
    };
    let mut eye = vec![
        icons::IconLayer::Stroke {
            d: "M2 12C7 3 17 3 22 12C17 21 7 21 2 12Z",
            color: theme.kit.text_secondary,
            width: 1.7,
        },
        icons::IconLayer::StrokeOval {
            cx: 12.0,
            cy: 12.0,
            r: 3.0,
            viewbox: 24.0,
            color: theme.kit.text_secondary,
            width: 1.7,
        },
    ];
    if !draft.reveal {
        eye.push(icons::IconLayer::Stroke {
            d: "M4 3L20 21",
            color: theme.kit.text_secondary,
            width: 1.7,
        });
    }
    h_flex()
        .id("op-harness-key")
        .w_full()
        .h(theme.kit.density.control_height())
        .pl(11.0)
        .pr(4.0)
        .gap(4.0)
        .rounded(6.0)
        .items_center()
        .bg(theme.kit.surface)
        .border_1()
        .border_color(if focused {
            theme.kit.accent
        } else {
            theme.kit.border
        })
        .track_focus(&handle)
        .key_context("TextInput")
        .cursor(CursorStyle::Text)
        .a11y_role(jian_ui::accesskit::Role::TextInput)
        .a11y_label(if password {locale.text("管理员密码","Password")} else {t(locale, "op.harness_api_key")})
        .on_click(move |_, win, _| win.focus(&handle))
        .on_key_down(move |ev, _, app| {
            control.update(app, |field, c| {
                let mods = ev.keystroke.modifiers;
                let extend = mods.contains(Modifiers::SHIFT);
                match ev.keystroke.key.as_str() {
                    "backspace" => field.backspace(),
                    "delete" => field.delete_forward(),
                    "arrowleft" => field.move_left(extend),
                    "arrowright" => field.move_right(extend),
                    "home" => field.set_selection_utf16(0, 0),
                    "end" => {
                        let n = field.value().encode_utf16().count() as u32;
                        field.set_selection_utf16(n, n);
                    }
                    "a" if mods.intersects(Modifiers::META | Modifiers::CONTROL) => {
                        field.select_all()
                    }
                    "enter" | "tab" | "escape" => return false,
                    _ if !mods
                        .intersects(Modifiers::META | Modifiers::CONTROL | Modifiers::ALT)
                        && !ev.raw_key.is_empty()
                        && !ev.raw_key.chars().any(char::is_control) =>
                    {
                        field.insert_str(&ev.raw_key)
                    }
                    _ => return false,
                }
                c.notify();
                true
            })
        })
        .child(
            div().flex_1().min_w(0.0).overflow_hidden().child(
                CaretTextLine::new(value)
                    .size(13.5)
                    .caret(focused.then_some(pos))
                    .color(theme.kit.text_primary)
                    .caret_color(theme.kit.accent)
                    .placeholder(if password {locale.text("请输入新密码","Password")} else {t(locale, "settings.key_hint")})
                    .placeholder_color(theme.kit.text_muted),
            ),
        )
        .child(
            icons::icon_button(
                "settings-show-key",
                icons::SvgIcon::new(16.0, eye),
                26.0,
                theme.hover_bg,
                move |_, _, app| edit(&entity, app, |d| d.reveal = !d.reveal),
            )
            .a11y_label(t(
                locale,
                if draft.reveal {
                    "settings.hide"
                } else {
                    "settings.show"
                },
            )),
        )
}

fn choose(
    entity: &Entity<OpenLarkAppView>,
    app: &mut App,
    preset: BuiltinAgentPresetKey,
    kind: BuiltinAgentKind,
) {
    entity.update(app, |v, cx| {
        if let Some(draft) = v
            .admin_extras
            .settings
            .as_mut()
            .and_then(|s| match s.page {SettingsPage::Knowledge=>s.knowledge.as_mut(),SettingsPage::Account=>s.migration.as_mut(),_=>s.design.as_mut()})
        {
            draft.choose(preset, kind, cx.app_mut());
            cx.notify();
        }
    });
}

fn provider_menu(
    draft: &DesignDraft,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    win: &Window,
) -> Div {
    let mut list = v_flex().w_full().p(5.0);
    for (index, preset) in BUILTIN_AGENT_PRESETS.iter().copied().enumerate() {
        let e = entity.clone();
        let active = preset.key == draft.preset;
        let label = if preset.key == BuiltinAgentPresetKey::Custom {
            t(locale, "settings.custom")
        } else {
            preset.display_name
        };
        list = list.child(
            h_flex()
                .id(("harness-provider", index))
                .w_full()
                .h(33.0)
                .px(10.0)
                .items_center()
                .justify_between()
                .rounded(5.0)
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .when(active, |d| d.bg(theme.active_bg))
                .on_click(move |_, _, app| choose(&e, app, preset.key, preset.kind))
                .child(text(label).size(13.5).color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.text_primary
                }))
                .when(active, |d| d.child(icons::check(15.0, theme.kit.accent))),
        );
    }
    let (w, h) = win.viewport_size();
    let anchor = win
        .element_bounds(&"op-provider-picker".into())
        .unwrap_or(Rect::xywh((w - 240.0) * 0.5, 120.0, 240.0, 34.0));
    let mw = anchor.size.x.min(w - 16.0);
    let mh = (h - 24.0).clamp(120.0, 286.0);
    let x = anchor.origin.x.clamp(8.0, (w - mw - 8.0).max(8.0));
    let y = (anchor.origin.y + anchor.size.y + 5.0)
        .min(h - mh - 8.0)
        .max(8.0);
    let close = entity.clone();
    let esc = entity.clone();
    let popup = div()
        .id("settings-provider-menu")
        .w(mw)
        .h(mh)
        .bg(theme.canvas_bg)
        .rounded(8.0)
        .shadow_md()
        .border_1()
        .border_color(theme.kit.border)
        .block_mouse()
        .overflow_hidden()
        .child(
            VScroll::new("settings-providers", draft.provider_scroll, list)
                .theme(theme.kit)
                .on_scroll(move |dy, max, _, app| {
                    edit(&entity, app, |d| {
                        d.provider_scroll = (d.provider_scroll - dy).clamp(0.0, max)
                    })
                }),
        );
    div()
        .absolute()
        .child(
            deferred(
                div()
                    .w(w)
                    .h(h)
                    .block_mouse()
                    .on_click(move |_, _, app| edit(&close, app, |d| d.picking = false))
                    .on_key_down(move |ev, _, app| {
                        if ev.keystroke.key == "escape" {
                            edit(&esc, app, |d| d.picking = false);
                            true
                        } else {
                            false
                        }
                    }),
            )
            .with_priority(85)
            .with_bounds(Rect::xywh(0.0, 0.0, w, h)),
        )
        .child(
            deferred(popup)
                .with_priority(86)
                .with_bounds(Rect::xywh(x, y, mw, mh)),
        )
}

pub(super) fn render(
    draft: &DesignDraft,
    locale: Locale,
    mut theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    width: f32,
    win: &Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let narrow = width < 440.0;
    let tr = |key| t(locale, key);
    theme.kit.radius_md = 6.0;
    theme.kit.focus_ring = theme.kit.accent;
    theme.kit.focus_ring_width = 1.0;
    let pair = || {
        if narrow {
            v_flex().w_full().gap(14.0)
        } else {
            h_flex().w_full().gap(16.0)
        }
    };
    let field = || {
        v_flex()
            .gap(6.0)
            .when(narrow, |d| d.w_full())
            .when(!narrow, |d| d.flex_1().min_w(0.0))
    };
    let preset = builtin_agent_preset(draft.preset);
    let provider_name = if preset.key == BuiltinAgentPresetKey::Custom {
        tr("settings.custom")
    } else {
        preset.display_name
    };
    let show = entity.clone();
    let provider = field().child(label(tr("settings.provider"), theme)).child(
        h_flex()
            .id("op-provider-picker")
            .w_full()
            .h(theme.kit.density.control_height())
            .border_1()
            .border_color(if draft.picking {
                theme.kit.accent
            } else {
                theme.kit.border
            })
            .bg(theme.kit.surface)
            .px(11.0)
            .items_center()
            .justify_between()
            .rounded(6.0)
            .a11y_role(jian_ui::accesskit::Role::Button)
            .a11y_label(tr("settings.provider"))
            .cursor_pointer()
            .hover(|s| s.border_color(theme.kit.accent))
            .on_click(move |_, _, app| {
                edit(&show, app, |d| {
                    d.reveal = false;
                    d.picking = true;
                    d.provider_scroll = 0.0;
                })
            })
            .child(
                text(provider_name)
                    .size(14.0)
                    .weight(500)
                    .color(theme.kit.text_primary),
            )
            .child(icons::chevron_down(14.0, theme.kit.text_secondary)),
    );
    let name = field().child(label(tr("settings.display"), theme)).child(
        Input::new("op-provider-name", draft.name.clone())
            .label(tr("settings.display"))
            .theme(theme.kit),
    );
    let model = field().child(label(tr("op.harness_model"), theme)).child(
        Input::new("op-harness-model", draft.model.clone())
            .label(tr("op.harness_model"))
            .theme(theme.kit),
    );
    let mut formats = h_flex()
        .w_full()
        .p(3.0)
        .gap(3.0)
        .h(theme.kit.density.control_height())
        .rounded(6.0)
        .bg(theme.sidebar_bg);
    for (index, kind) in [BuiltinAgentKind::OpenAiCompat, BuiltinAgentKind::Anthropic]
        .into_iter()
        .enumerate()
    {
        let available = kind == preset.kind || preset.alt_kind == Some(kind);
        let selected = draft.kind == kind;
        let e = entity.clone();
        let name = if kind == BuiltinAgentKind::Anthropic {
            "Anthropic"
        } else {
            tr("settings.compatible")
        };
        formats = formats.child(
            h_flex()
                .id(("op-protocol", index))
                .flex_1()
                .h_full()
                .items_center()
                .justify_center()
                .rounded(5.0)
                .when(available, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| choose(&e, app, preset.key, kind))
                })
                .when(!available, |d| d.cursor(CursorStyle::NotAllowed))
                .when(selected, |d| d.bg(theme.canvas_bg))
                .child(
                    text(name)
                        .size(12.0)
                        .weight(if selected { 600 } else { 400 })
                        .color(if selected {
                            theme.kit.accent
                        } else if available {
                            theme.kit.text_primary
                        } else {
                            theme.kit.text_muted
                        }),
                ),
        );
    }
    let protocol = field()
        .child(label(tr("settings.protocol"), theme))
        .child(formats);
    let url = v_flex()
        .w_full()
        .gap(6.0)
        .child(label(tr("op.harness_base_url"), theme))
        .child(
            Input::new("op-harness-url", draft.endpoint.clone())
                .label(tr("op.harness_base_url"))
                .disabled(matches!(
                    preset.key,
                    BuiltinAgentPresetKey::Anthropic | BuiltinAgentPresetKey::OpenAi
                ))
                .theme(theme.kit),
        );
    let key = v_flex()
        .w_full()
        .gap(6.0)
        .child(
            h_flex()
                .gap(6.0)
                .items_center()
                .child(label(tr("op.harness_api_key"), theme))
                .child(
                    text(tr("settings.optional"))
                        .size(12.0)
                        .color(theme.kit.text_muted),
                ),
        )
        .child(key_field(draft, locale, theme, entity.clone(), win, cx));
    v_flex()
        .id("settings-ai-design")
        .w_full()
        .gap(15.0)
        .child(section(tr("settings.builtin"), theme))
        .child(pair().child(provider).child(name))
        .child(pair().child(protocol).child(model))
        .child(url)
        .child(key)
        .child(crate::text_wrap::wrapped_text(
            &format!("{}{}", tr("settings.key_hint2"), tr("settings.session")),
            (width / 7.0) as usize,
            12.0,
            theme.kit.text_secondary,
            400,
        ))
        .when(draft.picking, |d| {
            d.child(provider_menu(draft, locale, theme, entity, win))
        })
}
