use super::cloud_api::Region;
use jian_kit::{Density, ThemeMode};
use jian_ui::prelude::*;
use openlark_ui::{icons, OpenLarkTheme};

#[derive(Clone, Copy)]
pub enum Action {
    SignIn,
    Switch,
    Cancel,
    Retry,
    Pin,
}
pub struct Login {
    pub region: Region,
    pub message: &'static str,
    pub busy: bool,
    pub retry: bool,
    pub pin_allowed: bool,
    pub action: Option<Action>,
}
impl Login {
    pub fn new(region: Region) -> Self {
        Self {
            region,
            message: "使用 ZSeven 账号访问你的云文档和附件",
            busy: false,
            retry: false,
            pin_allowed: false,
            action: None,
        }
    }
}

impl Render for Login {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = OpenLarkTheme::resolve(ThemeMode::Light, Density::Default);
        let kit = theme.kit;
        let e = cx.entity();
        let button = |id: &'static str, label: &'static str, action: Action, primary: bool| {
            let e = e.clone();
            h_flex()
                .id(id)
                .w_full()
                .h(42.0)
                .items_center()
                .justify_center()
                .rounded(9.0)
                .cursor_pointer()
                .a11y_role(jian_ui::accesskit::Role::Button)
                .a11y_label(label)
                .bg(if primary {
                    kit.accent
                } else {
                    theme.surface_card
                })
                .hover(move |s| {
                    s.bg(if primary {
                        kit.accent_hover
                    } else {
                        theme.hover_bg
                    })
                })
                .on_click(move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.action = Some(action);
                        cx.notify()
                    })
                })
                .child(text(label).size(14.0).weight(600).color(if primary {
                    Color::WHITE
                } else {
                    kit.text_secondary
                }))
        };
        let (region, switch) = match self.region {
            Region::Cn => ("中国大陆", "切换至海外服务"),
            Region::Global => ("海外", "切换至中国大陆服务"),
        };
        let mut actions = v_flex().w_full().gap(6.0);
        if self.busy {
            actions = actions.child(button("cancel", "取消", Action::Cancel, false));
        } else {
            if self.retry {
                actions = actions.child(button("retry", "重新连接", Action::Retry, true));
            }
            if self.pin_allowed {
                actions = actions.child(button(
                    "offline-pin",
                    "打开已固定的离线项目",
                    Action::Pin,
                    false,
                ));
            }
            actions = actions
                .child(button(
                    "signin",
                    "使用 ZSeven 登录",
                    Action::SignIn,
                    !self.retry,
                ))
                .child(button("switch", switch, Action::Switch, false));
        }
        v_flex()
            .size_full()
            .bg(theme.sidebar_bg)
            .items_center()
            .justify_center()
            .gap(20.0)
            .child(
                v_flex()
                    .w(418.0)
                    .p(36.0)
                    .items_center()
                    .gap(14.0)
                    .rounded(20.0)
                    .bg(theme.surface_card)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .child(icons::openlark_logo(54.0))
                    .child(
                        text("OpenLark")
                            .size(28.0)
                            .weight(700)
                            .color(kit.text_primary),
                    )
                    .child(text(self.message).size(14.0).color(kit.text_secondary))
                    .child(
                        h_flex()
                            .w_full()
                            .p(14.0)
                            .rounded(10.0)
                            .items_center()
                            .gap(10.0)
                            .bg(theme.active_bg)
                            .child(icons::cloud_check(20.0, kit.accent))
                            .child(text(region).size(13.0).weight(600).color(kit.text_primary))
                            .child(div().flex_1())
                            .child(
                                text(self.region.origin().trim_start_matches("https://"))
                                    .size(13.0)
                                    .color(kit.text_secondary),
                            ),
                    )
                    .child(actions),
            )
            .child(
                text("每个账号免费享有 1 GB 云空间")
                    .size(12.0)
                    .color(kit.text_secondary),
            )
    }
}
