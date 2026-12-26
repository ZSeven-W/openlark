//! Session-only form. Neither drafts nor delivery state are part of WorkspaceSnapshot.
use super::*;
use crate::text_wrap::wrapped_text;
use serde_json::json;
use uuid::Uuid;

#[derive(Default, PartialEq)]
enum Delivery {
    #[default]
    Draft,
    Sending,
    Received,
    Failed,
    Limited,
}

#[derive(Default)]
pub(crate) struct Feedback {
    input: Option<Entity<feedback_input::Field>>,
    category: usize,
    delivery: Delivery,
    pending: Option<String>,
    retry: Option<(usize, String, String)>,
}

const CATEGORIES: [&str; 3] = ["bug", "idea", "rant"];
const MAX: usize = 2000;

impl Feedback {
    pub(super) fn open(&mut self, cx: &mut Context<OpenLarkAppView>) {
        self.input
            .get_or_insert_with(|| cx.new_entity(|_| feedback_input::Field::default()));
    }

    fn prepare(&mut self, raw: &str) {
        let message = raw.trim();
        if self.delivery == Delivery::Sending || message.is_empty() || raw.chars().count() > MAX {
            return;
        }
        let id = match &self.retry {
            Some((kind, value, id)) if *kind == self.category && value == message => id.clone(),
            _ => Uuid::new_v4().to_string(),
        };
        self.retry = Some((self.category, message.to_owned(), id.clone()));
        self.pending = Some(
            json!({
                "id":id, "category": CATEGORIES[self.category], "message": message,
                "platform": if cfg!(target_arch="wasm32") { "web" } else { std::env::consts::OS },
                "version": env!("CARGO_PKG_VERSION"),
            })
            .to_string(),
        );
        self.delivery = Delivery::Sending;
    }
}

impl OpenLarkAppView {
    pub fn take_feedback(&mut self) -> Option<String> {
        self.feedback.pending.take()
    }

    pub fn finish_feedback(&mut self, status: u16, cx: &mut Context<Self>) {
        let f = &mut self.feedback;
        if f.delivery != Delivery::Sending {
            return;
        }
        f.delivery = match status {
            200 => {
                f.retry = None;
                f.category = 0;
                if let Some(input) = &f.input {
                    cx.update_entity(input, |s, c| {
                        *s = feedback_input::Field::default();
                        c.notify()
                    });
                }
                Delivery::Received
            }
            429 => Delivery::Limited,
            _ => Delivery::Failed,
        };
        cx.notify();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn feedback_focused(&self, window: &Window, app: &App) -> bool {
        self.admin_extras
            .settings
            .as_ref()
            .is_some_and(|s| s.page == SettingsPage::Feedback)
            && self
                .feedback
                .input
                .as_ref()
                .is_some_and(|i| window.is_focused(i.read(app).text.focus_handle()))
    }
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
    let f = &view.feedback;
    let kit = theme.kit;
    let units = ((width - 18.) / 7.3).max(16.) as usize;
    let body = v_flex().w_full().gap(16.);
    if !view.web_storage {
        return body
            .child(wrapped_text(
                locale.text(
                    "自建版可在 GitHub 公开反馈。请勿填写敏感信息。",
                    "Self-hosted? GitHub issues are public. Omit private details.",
                ),
                units,
                13.,
                kit.text_secondary,
                400,
            ))
            .child(h_flex().child(action(
                "feedback-issues",
                "GitHub Issues ↗",
                false,
                theme,
                move |_, app| {
                    entity.update(app, |v, cx| {
                        v.web_action = Some("feedback-issues");
                        cx.notify()
                    })
                },
            )));
    }
    if f.delivery == Delivery::Received || f.delivery == Delivery::Sending {
        let done = f.delivery == Delivery::Received;
        let message = if done {
            locale.text("反馈已收到，谢谢你！", "Thanks, we received your feedback!")
        } else {
            locale.text("正在发送…", "Sending…")
        };
        return body
            .pt(64.)
            .items_center()
            .child(
                h_flex()
                    .size(48.)
                    .rounded(24.)
                    .bg(if done {
                        theme.status_done_bg
                    } else {
                        theme.active_bg
                    })
                    .items_center()
                    .justify_center()
                    .child(if done {
                        icons::check(24., theme.status_done_fg)
                    } else {
                        icons::comment(24., kit.accent)
                    }),
            )
            .child(text(message).size(15.).weight(600).color(kit.text_primary))
            .when(done, |d| {
                d.child(action(
                    "feedback-again",
                    locale.text("再写一条", "Send another"),
                    false,
                    theme,
                    move |_, app| {
                        entity.update(app, |v, cx| {
                            v.feedback.delivery = Delivery::Draft;
                            cx.notify()
                        })
                    },
                ))
            });
    }
    let Some(input) = f.input.as_ref() else {
        return body;
    };
    let value = cx.read_entity(input).text.value();
    let count = value.chars().count();
    let valid = !value.trim().is_empty() && count <= MAX;
    let mut choices = h_flex().gap(8.).w_full();
    let compact = width < 420.;
    for (idx, title) in [
        locale.text("遇到问题", "Bug"),
        locale.text("功能建议", "Idea"),
        locale.text("想吐槽", "Rant"),
    ]
    .into_iter()
    .enumerate()
    {
        let selected = idx == f.category;
        let color = if selected {
            kit.accent
        } else {
            kit.text_secondary
        };
        let e = entity.clone();
        let icon = match idx {
            0 => icons::SvgIcon::new(
                16.,
                vec![icons::IconLayer::Stroke {
                    d: "M12 3L2 21H22L12 3Z M12 9V14 M12 17V18",
                    color,
                    width: 1.8,
                }],
            ),
            1 => icons::sparkles(16., color),
            _ => icons::comment(16., color),
        };
        choices = choices.child(
            h_flex()
                .id(format!("feedback-{}", CATEGORIES[idx]))
                .flex_1()
                .min_w(0.)
                .h(if compact { 34. } else { 42. })
                .gap(7.)
                .justify_center()
                .items_center()
                .rounded(9.)
                .border_1()
                .border_color(if selected { kit.accent } else { kit.border })
                .when(selected, |d| d.bg(theme.active_bg))
                .when(!selected, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .cursor_pointer()
                .a11y_role(jian_ui::accesskit::Role::Button)
                .a11y_label(title)
                .on_click(move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.feedback.category = idx;
                        cx.notify()
                    })
                })
                .when(!compact, |d| d.child(icon))
                .child(
                    text(title)
                        .size(if compact { 12. } else { 13. })
                        .weight(if selected { 600 } else { 450 })
                        .color(color),
                ),
        );
    }
    let error = match f.delivery {
        Delivery::Failed => Some(locale.text(
            "发送失败，内容已保留，请重试。",
            "Not sent. Your draft is here. Try again.",
        )),
        Delivery::Limited => Some(locale.text(
            "提交过于频繁，请稍后再试。",
            "Too many reports. Try again later.",
        )),
        _ => None,
    };
    let label = locale.text("哪里用着不顺手？", "What could work better?");
    let send = locale.text("提交反馈", "Send feedback");
    let button = if valid {
        let field = input.clone();
        action("feedback-submit", send, true, theme, move |win, app| {
            let raw = field.read(app).text.value().to_owned();
            win.blur();
            entity.update(app, |v, cx| {
                v.feedback.prepare(&raw);
                cx.notify()
            })
        })
    } else {
        h_flex()
            .px(12.)
            .h(30.)
            .rounded(6.)
            .items_center()
            .bg(theme.sidebar_bg)
            .child(text(send).size(13.).weight(500).color(kit.text_muted))
    };
    body.child(choices)
        .child(
            v_flex()
                .gap(8.)
                .w_full()
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(text(label).size(13.).weight(550).color(kit.text_primary))
                        .child(
                            text(format!("{count} / {MAX}"))
                                .size(12.)
                                .color(if count > MAX {
                                    theme.status_rev_fg
                                } else {
                                    kit.text_muted
                                }),
                        ),
                )
                .child(feedback_input::render(input, width, label, theme, win, cx)),
        )
        .child(wrapped_text(
            locale.text(
                "仅向 OpenLark 团队发送反馈、平台和版本。请勿填写密码或密钥。",
                "Only feedback, platform and version go to OpenLark. Omit passwords and keys.",
            ),
            units,
            12.,
            kit.text_secondary,
            400,
        ))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(8.)
                .child(div().flex_1().min_w(0.).when_some(error, |d, msg| {
                    d.child(wrapped_text(
                        msg,
                        units.saturating_sub(17),
                        12.5,
                        theme.status_rev_fg,
                        500,
                    ))
                }))
                .child(button),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn feedback_is_minimal_and_retries_are_idempotent() {
        let mut f = Feedback::default();
        for invalid in ["  \n".to_owned(), "文".repeat(2001)] {
            f.prepare(&invalid);
            assert!(f.pending.is_none());
        }
        f.category = 2;
        f.prepare("  难用\n😅  ");
        let first = f.pending.take().unwrap();
        let report: serde_json::Value = serde_json::from_str(&first).unwrap();
        assert_eq!(report.as_object().unwrap().len(), 5);
        assert_eq!(report["category"], "rant");
        assert_eq!(report["message"], "难用\n😅");
        f.prepare("duplicate");
        assert!(f.pending.is_none());
        f.delivery = Delivery::Failed;
        f.prepare("难用\n😅");
        assert_eq!(f.pending.take().unwrap(), first);
        f.delivery = Delivery::Failed;
        f.prepare("编辑后");
        assert!(!f.pending.unwrap().contains(report["id"].as_str().unwrap()));
    }
}
