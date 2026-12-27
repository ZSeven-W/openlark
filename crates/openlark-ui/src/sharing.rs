//! The hosted owner controls are shared by the desktop and WASM hosts.
use crate::{icons, theme::OpenLarkTheme, OpenLarkAppView};
use jian_kit::prelude::*;
use jian_ui::prelude::*;
use serde_json::{json, Value};

#[derive(Default)]
pub(crate) struct Panel {
    doc: Option<u64>,
    visible: bool,
    edit: bool,
    protected: bool,
    days: u64,
    busy: bool,
    active: bool,
    link: Option<String>,
    password: String,
    action: Option<Value>,
    scroll: f32,
}
impl OpenLarkAppView {
    pub fn link_pending(&self) -> bool {
        self.links
            .action
            .as_ref()
            .is_some_and(|p| p["action"] == "share")
    }
    pub fn take_link_action(&mut self) -> Option<String> {
        if !self.web_storage {
            return None;
        }
        let doc = self.active_doc_meta().filter(|m| !m.trashed).map(|m| m.id);
        if !self.share_drawer_open || doc.is_none() {
            self.links.visible = false;
            self.links.action = None;
            return None;
        }
        if !self.links.visible && self.links.doc == doc {
            self.links.visible = true;
            self.links.busy = true;
            let known = self
                .links
                .link
                .as_ref()
                .and_then(|url| url.split_once("#share="))
                .map(|(_, token)| token);
            return Some(json!({"id":doc,"action":"status","known":known}).to_string());
        }
        if self.links.doc != doc {
            self.links = Panel {
                doc,
                visible: true,
                days: 7,
                busy: true,
                ..Default::default()
            };
            return Some(json!({"id":doc,"action":"status"}).to_string());
        }
        self.links.action.take().map(|v| v.to_string())
    }
    pub fn finish_link(&mut self, id: u64, response: &str, cx: &mut Context<Self>) {
        if self.links.doc != Some(id) {
            return;
        }
        let p = &mut self.links;
        let data = serde_json::from_str::<Value>(response).unwrap_or_default();
        p.busy = false;
        let l = self.admin_extras.locale;
        if let Some(active) = data["active"].as_bool() {
            if !active || data["matches"] != true {
                p.link = None;
                p.password.clear();
            }
            p.active = active;
            p.edit = data["editable"].as_bool().unwrap_or(false);
            p.protected = data["protected"].as_bool().unwrap_or(false);
        } else if let Some(token) = data["token"]
            .as_str()
            .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            p.active = true;
            p.link = Some(format!(
                "{}/#share={}",
                self.server_url.trim_end_matches('/'),
                token
            ));
            self.push_toast(
                l.text("链接已生成，请复制后分享", "Link ready to copy"),
                ToastKind::Success,
                cx,
            );
        } else if data["revoked"] == true {
            *p = Panel {
                doc: Some(id),
                visible: true,
                days: 7,
                ..Default::default()
            };
            self.push_toast(
                l.text("已停止分享", "Sharing stopped"),
                ToastKind::Success,
                cx,
            )
        } else if data["copied"] == true {
            self.push_toast(l.text("已复制", "Copied"), ToastKind::Success, cx)
        } else {
            self.push_toast(
                l.text(
                    "未完成，请检查同步状态或剪贴板权限",
                    "Check sync or clipboard access",
                ),
                ToastKind::Warning,
                cx,
            )
        }
        cx.notify()
    }
}

pub(crate) fn popover(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    e: Entity<OpenLarkAppView>,
    window: &Window,
) -> Div {
    let (vw, vh) = window.viewport_size();
    let sa = window.display_metrics().effective_safe_area();
    let header = window
        .element_bounds(&"hdr-share-btn".into())
        .unwrap_or(Rect::xywh(
            vw - 96. - sa.right,
            sa.top + 10. + view.titlebar_inset,
            80.,
            32.,
        ));
    let w = 356f32.min((vw - sa.left - sa.right - 20.).max(1.));
    let x = (header.origin.x + header.size.x - w + 4.)
        .clamp(sa.left + 10., (vw - sa.right - 10. - w).max(sa.left + 10.));
    let y = header.origin.y + header.size.y + 11.;
    let tip = (header.origin.x + header.size.x * 0.5).clamp(x + 16., (x + w - 16.).max(x + 16.));
    let state = &view.links;
    let height: f32 = if view.active_doc_meta().is_none() {
        118.
    } else if state.link.is_some() {
        if state.protected {
            246.
        } else {
            204.
        }
    } else {
        304. + if state.active { 40. } else { 0. }
            + if w < 330.
                || !matches!(
                    view.admin_extras.locale,
                    crate::i18n::Locale::ZhCn | crate::i18n::Locale::ZhTw
                )
            {
                18.
            } else {
                0.
            }
    };
    let h = height.min((vh - y - sa.bottom - 8.).max(60.));
    let mut kit = theme.kit;
    kit.density = Density::Compact;
    kit.radius_md = 14.;
    kit.border_strong = kit.border;
    kit.surface_elevated = theme.canvas_bg;
    let scroller = e.clone();
    let body = VScroll::new(
        "share-scroll",
        state.scroll,
        body(view, theme, e.clone(), w),
    )
    .theme(kit)
    .on_scroll(move |dy, max, _, app| {
        scroller.update(app, |v, cx| {
            v.links.scroll = (v.links.scroll - dy).clamp(0., max);
            cx.notify()
        })
    });
    let panel = Popover::new("cloud-share-panel", true, Rect::xywh(x, y, w, h), body)
        .theme(kit)
        .on_dismiss(move |_, app| {
            e.update(app, |v, cx| {
                v.share_drawer_open = false;
                cx.notify()
            })
        });
    let point = icons::SvgIcon::new(
        20.,
        vec![
            icons::IconLayer::Fill {
                d: "M0 13L10 3L20 13Z",
                viewbox: 20.,
                color: theme.canvas_bg,
                even_odd: false,
            },
            icons::IconLayer::Stroke {
                d: "M1 14L12 3L23 14",
                width: 1.2,
                color: kit.border,
            },
        ],
    )
    .id("share-anchor-tip");
    div()
        .child(panel)
        .child(deferred(point).with_priority(46).with_bounds(Rect::xywh(
            tip - 10.,
            y - 11.,
            20.,
            20.,
        )))
}

fn body(view: &OpenLarkAppView, theme: OpenLarkTheme, e: Entity<OpenLarkAppView>, w: f32) -> Div {
    let p = &view.links;
    let l = view.admin_extras.locale;
    let k = theme.kit;
    let close = e.clone();
    let mut content = v_flex().w_full().px(13.).pt(9.).pb(10.).gap(11.);
    let Some(doc) = view.active_doc_meta() else {
        return content.child(
            text(l.text("请先打开文档", "Open a document first"))
                .size(13.)
                .color(k.text_secondary),
        );
    };
    let id = doc.id;
    let title_limit = if w < 330. { 11 } else { 15 };
    let mut title = doc.title.chars().take(title_limit).collect::<String>();
    if title.len() < doc.title.len() {
        title.push('…')
    }
    let header = h_flex()
        .w_full()
        .gap(10.)
        .items_center()
        .child(
            h_flex()
                .size(34.)
                .justify_center()
                .items_center()
                .rounded(11.)
                .bg(theme.active_bg)
                .child(icons::link(18., k.accent)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w(0.)
                .overflow_hidden()
                .gap(2.)
                .child(
                    text(l.text("链接分享", "Share link"))
                        .size(15.)
                        .weight(650)
                        .color(k.text_primary),
                )
                .child(text(title).size(11.5).color(k.text_secondary)),
        )
        .child(
            icons::icon_button(
                "link-dismiss",
                icons::close(16., k.text_muted),
                26.,
                theme.hover_bg,
                move |_, _, app| {
                    close.update(app, |v, c| {
                        v.share_drawer_open = false;
                        c.notify()
                    })
                },
            )
            .a11y_label(crate::i18n::t(l, "common.close")),
        );
    content = content
        .child(header)
        .child(div().w_full().h(1.).bg(theme.border_subtle));
    let button = |action: &'static str, label: &'static str, selected: bool, primary: bool| {
        let sender = e.clone();
        let danger = action == "link-revoke";
        let fg = if primary {
            Color::WHITE
        } else if danger {
            k.destructive
        } else if selected {
            k.accent
        } else {
            k.text_secondary
        };
        let segment = matches!(
            action,
            "link-edit" | "link-view" | "link-day" | "link-week" | "link-month"
        );
        h_flex()
            .id(action)
            .flex_1()
            .min_w(0.)
            .h(if segment { 27. } else { 33. })
            .rounded(7.)
            .justify_center()
            .items_center()
            .gap(5.)
            .overflow_hidden()
            .when(primary, |d| d.bg(k.accent).hover(|s| s.bg(k.accent_hover)))
            .when(selected, |d| {
                d.bg(theme.canvas_bg).shadow(jian_ui::BoxShadow {
                    offset_x: 0.,
                    offset_y: 1.,
                    blur_radius: 4.,
                    spread_radius: 0.,
                    color: Color::rgba_u8(26, 48, 93, 0.1),
                })
            })
            .when(!selected && !primary, |d| d.hover(|s| s.bg(theme.hover_bg)))
            .a11y_role(jian_ui::accesskit::Role::Button)
            .a11y_label(label)
            .a11y_disabled(p.busy)
            .cursor_pointer()
            .on_click(move |_, _, app| {
                sender.update(app, |v, cx| {
                    v.links.choose(id, action);
                    cx.notify()
                })
            })
            .when(action == "link-copy" || action == "link-copy-pass", |d| {
                d.child(icons::copy(14., fg))
            })
            .when(action == "link-create", |d| d.child(icons::link(15., fg)))
            .child(
                text(label)
                    .size(if segment { 12. } else { 13. })
                    .weight(if primary || selected { 600 } else { 450 })
                    .color(fg),
            )
    };
    let line = || h_flex().w_full().items_center().gap(8.);
    let caption = |icon, label: &'static str| {
        h_flex()
            .items_center()
            .gap(6.)
            .min_w(0.)
            .overflow_hidden()
            .child(icon)
            .child(text(label).size(12.5).weight(500).color(k.text_primary))
    };
    let group = || {
        h_flex()
            .w((w * 0.55).clamp(146., 198.))
            .flex_shrink_0()
            .p(3.)
            .rounded(9.)
            .bg(theme.sidebar_bg)
            .gap(2.)
    };
    if let Some(url) = p.link.as_deref() {
        let tail = url.get(url.len().saturating_sub(6)..).unwrap_or_default();
        content = content
            .child(
                line()
                    .child(div().w(7.).h(7.).rounded(4.).bg(theme.status_done_fg))
                    .child(
                        text(l.text("链接生效中", "Link active"))
                            .size(12.)
                            .weight(550)
                            .color(theme.status_done_fg),
                    )
                    .child(div().flex_1())
                    .child(
                        text(if p.edit {
                            l.text("可编辑", "Edit")
                        } else {
                            l.text("只读", "View")
                        })
                        .size(12.)
                        .color(k.text_secondary),
                    ),
            )
            .child(
                line()
                    .p(4.)
                    .pl(9.)
                    .rounded(9.)
                    .bg(theme.sidebar_bg)
                    .child(
                        div().flex_1().min_w(0.).overflow_hidden().child(
                            text(format!(
                                "{} / …{tail}",
                                view.server_url.trim_start_matches("https://")
                            ))
                            .size(12.)
                            .color(k.text_secondary),
                        ),
                    )
                    .child(button(
                        "link-copy",
                        l.text("复制链接", "Copy link"),
                        false,
                        true,
                    )),
            );
        if !p.password.is_empty() {
            content = content.child(
                line()
                    .pl(8.)
                    .child(icons::lock(true, 14., k.text_muted))
                    .child(
                        div().flex_1().child(
                            text(p.password.clone())
                                .weight(550)
                                .size(13.)
                                .color(k.text_primary),
                        ),
                    )
                    .child(button(
                        "link-copy-pass",
                        l.text("复制密码", "Copy password"),
                        false,
                        false,
                    )),
            );
        }
    } else {
        let toggle = e.clone();
        content = content
            .child(
                line()
                    .justify_between()
                    .child(caption(
                        icons::globe(15., k.text_secondary),
                        l.text("访问权限", "Access"),
                    ))
                    .child(
                        group()
                            .child(button("link-view", l.text("只读", "View"), !p.edit, false))
                            .when(doc.kind == "doc", |d| {
                                d.child(button(
                                    "link-edit",
                                    l.text("可编辑", "Edit"),
                                    p.edit,
                                    false,
                                ))
                            }),
                    ),
            )
            .child(
                line()
                    .justify_between()
                    .child(caption(
                        icons::clock(15., k.text_secondary),
                        l.text("有效期", "Expires in"),
                    ))
                    .child(
                        group()
                            .child(button(
                                "link-day",
                                l.text("1 天", "1 day"),
                                p.days == 1,
                                false,
                            ))
                            .child(button(
                                "link-week",
                                l.text("7 天", "7 days"),
                                p.days == 7,
                                false,
                            ))
                            .child(button(
                                "link-month",
                                l.text("30 天", "30 days"),
                                p.days == 30,
                                false,
                            )),
                    ),
            )
            .child(
                line()
                    .h(26.)
                    .justify_between()
                    .child(caption(
                        icons::lock(true, 15., k.text_secondary),
                        l.text("添加访问密码", "Add password"),
                    ))
                    .child(
                        h_flex()
                            .id("link-password")
                            .w(34.)
                            .h(20.)
                            .p(3.)
                            .rounded(10.)
                            .items_center()
                            .when(p.protected, |d| d.justify_end())
                            .bg(if p.protected {
                                k.accent
                            } else {
                                k.border_strong
                            })
                            .cursor_pointer()
                            .a11y_role(jian_ui::accesskit::Role::Switch)
                            .a11y_label(l.text("添加访问密码", "Add password"))
                            .a11y_value(if p.protected { "on" } else { "off" })
                            .on_click(move |_, _, app| {
                                toggle.update(app, |v, cx| {
                                    v.links.choose(id, "link-password");
                                    cx.notify()
                                })
                            })
                            .child(div().size(14.).rounded(7.).bg(Color::WHITE)),
                    ),
            )
            .child(crate::text_wrap::wrapped_text(
                if p.edit {
                    l.text(
                        "持链接者可修改原文，旧链接会失效。",
                        "Anyone with access can edit the original. Replaces old link.",
                    )
                } else {
                    l.text(
                        "仅分享当前内容，不含评论和附件。新链接会替换旧链接。",
                        "Only this content, without comments or attachments. Replaces old link.",
                    )
                },
                ((w - 42.) / 6.7) as usize,
                11.5,
                k.text_secondary,
                400,
            ))
            .child(line().child(button(
                "link-create",
                if p.busy {
                    l.text("正在同步…", "Syncing…")
                } else if p.active {
                    l.text("生成替换链接", "Replace link")
                } else {
                    l.text("生成分享链接", "Create link")
                },
                false,
                true,
            )));
    }
    if p.active {
        content = content.child(line().child(button(
            "link-revoke",
            l.text("停止分享", "Stop sharing"),
            false,
            false,
        )));
    }
    content
}

impl Panel {
    fn choose(&mut self, id: u64, action: &str) {
        if self.busy || self.doc != Some(id) {
            return;
        }
        match action {
            "link-view" => self.edit = false,
            "link-edit" => self.edit = true,
            "link-password" => self.protected = !self.protected,
            "link-day" => self.days = 1,
            "link-week" => self.days = 7,
            "link-month" => self.days = 30,
            "link-create" => {
                let password = if self.protected {
                    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
                } else {
                    String::new()
                };
                self.action = Some(
                    json!({"action":"share","id":id,"password":password,"editable":self.edit,"days":self.days}),
                );
                self.password = password;
            }
            "link-revoke" => self.action = Some(json!({"action":"revoke","id":id})),
            "link-copy" | "link-copy-pass" => {
                self.action = Some(
                    json!({"action":"copy","id":id,"value":if action=="link-copy"{self.link.as_deref().unwrap_or("")}else{&self.password}}),
                )
            }
            _ => return,
        }
        self.busy = self.action.is_some();
    }
}
