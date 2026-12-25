use super::*;
use crate::text_wrap::wrapped_text;
use crate::views::knowledge_model::{KnowledgeModel, ModelConfig, Protocol};
use crate::views::op_harness::BuiltinHarnessConfig;

pub(super) fn draft(model: &KnowledgeModel, cx: &mut Context<OpenLarkAppView>) -> DesignDraft {
    let cfg = model.config.as_ref();
    let initial = BuiltinHarnessConfig {
        api_base_url: cfg.map(|c| c.api_base_url.clone()).unwrap_or_default(),
        model: cfg.map(|c| c.model.clone()).unwrap_or_default(),
        api_key: String::new(),
        ..Default::default()
    };
    DesignDraft::new(&initial, cx)
}

fn protocol_card(
    protocol: Protocol,
    selected: bool,
    compact: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let kit = theme.kit;
    let (id,title,caption,color,bg,icon)=match protocol{
        Protocol::Chat=>("provider-chat","Chat","OpenAI",kit.accent,theme.active_bg,
            "M5 4h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H9l-6 4V6a2 2 0 0 1 2-2Z M7 9h10M7 13h6"),
        Protocol::Responses=>("provider-responses","Responses","OpenAI",theme.memory_accent,theme.memory_soft,
            "M5 12v1 M9 7v11 M13 3v18 M17 8v9 M21 11v3"),
        Protocol::Messages=>("provider-messages","Messages","Anthropic",theme.status_rev_fg,theme.status_rev_bg,
            "M12 2v20 M2 12h20 M7 3.34l10 17.32 M3.34 7l17.32 10 M3.34 17l17.32-10 M7 20.66 17 3.34")
    };
    let active = if selected { kit.accent } else { kit.border };
    let badge = h_flex()
        .w(32.)
        .h(32.)
        .flex_shrink_0()
        .rounded(9.)
        .bg(if selected && protocol == Protocol::Chat {
            theme.canvas_bg
        } else {
            bg
        })
        .items_center()
        .justify_center()
        .child(icons::SvgIcon::new(
            18.,
            vec![icons::IconLayer::Stroke {
                d: icon,
                color,
                width: 2.,
            }],
        ));
    let copy = v_flex()
        .gap(3.)
        .flex_1()
        .min_w(0.)
        .child(
            text(title)
                .weight(600)
                .size(if compact { 12. } else { 13.5 })
                .color(kit.text_primary),
        )
        .child(text(caption).size(11.5).color(kit.text_secondary));
    let indicator = h_flex()
        .w(15.)
        .h(15.)
        .rounded(8.)
        .border_1()
        .border_color(active)
        .items_center()
        .justify_center()
        .when(selected, |d| {
            d.bg(kit.accent).child(icons::check(11., Color::WHITE))
        });
    let card = if compact {
        v_flex()
            .p(9.)
            .h(86.)
            .gap(6.)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(badge)
                    .child(indicator),
            )
            .child(copy)
    } else {
        h_flex()
            .px(12.)
            .h(72.)
            .gap(9.)
            .items_center()
            .child(badge)
            .child(copy)
            .child(indicator)
    };
    card.id(id)
        .flex_1()
        .min_w(0.)
        .rounded(11.)
        .border_1()
        .border_color(active)
        .bg(if selected {
            theme.active_bg
        } else {
            theme.canvas_bg
        })
        .cursor_pointer()
        .hover(|s| s.border_color(kit.accent))
        .a11y_role(jian_ui::accesskit::Role::Button)
        .a11y_label(format!("{caption} {title}"))
        .on_click(move |_, win, app| {
            entity.update(app, |v, cx| {
                let Some(s) = v.admin_extras.settings.as_mut() else {
                    return;
                };
                if s.protocol == protocol {
                    return;
                }
                s.protocol = protocol;
                win.focus(&s.focus);
                if let Some(d) = &mut s.knowledge {
                    d.reveal = false;
                    for input in [&d.key, &d.model, &d.endpoint] {
                        cx.update_entity(input, |i, c| {
                            i.set_value("");
                            c.notify()
                        });
                    }
                }
                cx.notify()
            })
        })
}

pub(super) fn render(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    width: f32,
    win: &Window,
    cx: &Context<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let en = locale == Locale::EnUs;
    let state = view.admin_extras.settings.as_ref().unwrap();
    let draft = state.knowledge.as_ref().unwrap();
    let enabled = view.knowledge_model.config.is_some();
    let kit = theme.kit;
    let compact = width < 530.;
    let mut cards = h_flex().w_full().gap(if compact { 6. } else { 12. });
    for protocol in [Protocol::Chat, Protocol::Responses, Protocol::Messages] {
        cards = cards.child(protocol_card(
            protocol,
            state.protocol == protocol,
            compact,
            theme,
            entity.clone(),
        ))
    }
    let label = |s: &'static str| text(s).weight(550).size(13.0).color(kit.text_primary);
    let mut form = if compact {
        v_flex().w_full().gap(14.)
    } else {
        h_flex().w_full().gap(14.)
    };
    let field = || {
        v_flex()
            .gap(7.)
            .when(compact, |d| d.w_full())
            .when(!compact, |d| d.flex_1().min_w(0.))
    };
    let model = if en { "Model ID" } else { "模型名称" };
    let key = if en { "API key" } else { "API 密钥" };
    let endpoint = if en { "Base URL" } else { "模型地址" };
    form = form
        .child(
            field().child(label(model)).child(
                Input::new("knowledge-id", draft.model.clone())
                    .label(model)
                    .theme(kit),
            ),
        )
        .child(field().child(label(key)).child(design::key_field(
            draft,
            locale,
            theme,
            entity.clone(),
            win,
            cx,
        )));
    let note = if en {
        "Only your question and related excerpts go to this provider. The key stays in memory for this session."
    } else {
        "仅发送问题和相关文档片段。密钥仅限本次会话，不同步到云端。"
    };
    let state_name = match (en, enabled) {
        (true, true) => "Enabled",
        (true, false) => "Search only",
        (false, true) => "模型已启用",
        (false, false) => "仅检索",
    };
    v_flex()
        .id("knowledge-settings")
        .w_full()
        .gap(20.)
        .child(
            v_flex()
                .w_full()
                .gap(10.)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(label(if en { "API format" } else { "接口协议" }))
                        .child(
                            h_flex()
                                .gap(5.)
                                .px(9.)
                                .h(22.)
                                .items_center()
                                .rounded(12.)
                                .bg(if enabled {
                                    theme.status_done_bg
                                } else {
                                    theme.sidebar_bg
                                })
                                .child(div().w(6.).h(6.).rounded(3.).bg(if enabled {
                                    kit.success
                                } else {
                                    kit.text_muted
                                }))
                                .child(text(state_name).size(11.5).weight(500).color(if enabled {
                                    theme.status_done_fg
                                } else {
                                    kit.text_secondary
                                })),
                        ),
                )
                .child(cards),
        )
        .child(
            v_flex()
                .w_full()
                .gap(7.)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(label(endpoint))
                        .child(
                            text(state.protocol.path())
                                .size(11.5)
                                .color(kit.text_secondary),
                        ),
                )
                .child(
                    Input::new("knowledge-url", draft.endpoint.clone())
                        .label(endpoint)
                        .theme(kit),
                ),
        )
        .child(form)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(10.)
                .p(13.)
                .rounded(9.)
                .bg(theme.sidebar_bg)
                .child(icons::shield(17., kit.text_secondary))
                .child(div().flex_1().min_w(0.).child(wrapped_text(
                    note,
                    ((width - 65.) / 7.).max(23.) as usize,
                    12.5,
                    kit.text_secondary,
                    400,
                ))),
        )
}

pub(super) fn footer(
    row: Div,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    locale: Locale,
    enabled: bool,
) -> Div {
    let en = locale == Locale::EnUs;
    let e = entity.clone();
    row.child(action(
        "knowledge-disable",
        if !enabled {
            t(locale, "common.cancel")
        } else if en {
            "Search only"
        } else {
            "改用检索"
        },
        false,
        theme,
        move |win, app| {
            win.blur();
            e.update(app, |v, cx| {
                if enabled {
                    v.knowledge_model = Default::default();
                }
                v.admin_extras.settings = None;
                cx.notify()
            })
        },
    ))
    .child(action(
        "knowledge-enable",
        if en { "Enable" } else { "启用模型" },
        true,
        theme,
        move |win, app| {
            entity.update(app, |v, cx| {
                let Some(d) = v
                    .admin_extras
                    .settings
                    .as_ref()
                    .and_then(|s| s.knowledge.as_ref())
                else {
                    return;
                };
                let cfg = ModelConfig {
                    protocol: v.admin_extras.settings.as_ref().unwrap().protocol,
                    api_base_url: cx.read_entity(&d.endpoint).value().trim().into(),
                    model: cx.read_entity(&d.model).value().trim().into(),
                    api_key: cx.read_entity(&d.key).value().trim().into(),
                };
                if !KnowledgeModel::valid(&cfg) {
                    v.push_toast(
                        if en {
                            "Enter an HTTPS or loopback URL, a model and a new API key."
                        } else {
                            "请填写 HTTPS 或本机服务地址、模型名称和密钥。"
                        },
                        ToastKind::Error,
                        cx,
                    );
                    cx.notify();
                    return;
                }
                win.blur();
                v.knowledge_model = Default::default();
                v.knowledge_model.config = Some(cfg);
                v.admin_extras.settings = None;
                cx.notify()
            })
        },
    ))
}
