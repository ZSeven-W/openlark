//! The hosted owner controls are shared by the desktop and WASM hosts.
use crate::{icons, theme::OpenLarkTheme, OpenLarkAppView};
use jian_kit::prelude::*;
use jian_ui::prelude::*;
use serde_json::{json, Value};

#[derive(Default)]
pub(crate) struct Panel {
    doc: Option<u64>,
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
            self.links.doc = None;
            self.links.action = None;
            return None;
        }
        if self.links.doc != doc {
            self.links = Panel {
                doc,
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

pub fn render(view: &OpenLarkAppView, t: OpenLarkTheme, entity: Entity<OpenLarkAppView>) -> Div {
    let p = &view.links;
    let l = view.admin_extras.locale;
    let kit = t.kit;
    let close = entity.clone();
    let mut panel = v_flex()
        .id("cloud-share-panel")
        .w(320.)
        .h_full()
        .flex_shrink_0()
        .bg(t.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .px(18.)
                .h(60.)
                .items_center()
                .gap(9.)
                .child(icons::link(19., kit.accent))
                .child(
                    text(l.text("链接分享", "Share link"))
                        .size(16.)
                        .weight(600)
                        .color(kit.text_primary),
                )
                .child(div().flex_1())
                .child(icons::icon_button(
                    "link-dismiss",
                    icons::close(16., kit.text_secondary),
                    28.,
                    t.hover_bg,
                    move |_, _, app| {
                        close.update(app, |v, cx| {
                            v.share_drawer_open = false;
                            cx.notify()
                        })
                    },
                )),
        );
    let Some(doc) = view.active_doc_meta().filter(|m| !m.trashed) else {
        return panel.child(
            div()
                .p(18.)
                .child(text(l.text("请先打开文档", "Open a document first"))),
        );
    };
    let id = doc.id;
    let title = doc.title.chars().take(22).collect::<String>();
    let button = |action: &'static str, label: &'static str, selected: bool, primary: bool| {
        let e = entity.clone();
        h_flex().id(action).flex_1().min_w(0.).h(34.).rounded(7.).border_1()
        .bg(if primary{kit.accent}else if selected{t.active_bg}else{kit.surface})
        .border_color(if selected||primary{kit.accent}else{kit.border})
        .items_center().justify_center().cursor_pointer()
        .a11y_role(jian_ui::accesskit::Role::Button).a11y_label(label)
        .on_click(move|_,_,app|e.update(app,|v,cx|{
            let state=&mut v.links;
            if state.busy || state.doc!=Some(id){return}
            match action{
                "link-view"=>state.edit=false,
                "link-edit"=>state.edit=true,
                "link-password"=>state.protected = !state.protected,
                "link-day"=>state.days=1,"link-week"=>state.days=7,"link-month"=>state.days=30,
                "link-create"=>{
                    let password=if state.protected{uuid::Uuid::new_v4().simple().to_string()[..12].to_string()}else{String::new()};
                    state.action=Some(json!({"action":"share","id":id,"password":password,"editable":state.edit,"days":state.days}));
                    state.password=password;
                }
                "link-revoke"=>state.action=Some(json!({"action":"revoke","id":id})),
                "link-copy"|"link-copy-pass"=>state.action=Some(json!({"action":"copy","id":id,"value":if action=="link-copy"{state.link.as_deref().unwrap_or("")}else{&state.password}})),
                _=>return
            }
            state.busy=state.action.is_some();
            cx.notify()
        }))
        .child(text(label).size(12.5).weight(550).color(if primary{Color::WHITE}else if selected{kit.accent}else{kit.text_primary}))
    };
    let section = |label| {
        div()
            .pt(7.)
            .child(text(label).size(12.).color(kit.text_secondary))
    };
    let line = || h_flex().w_full().gap(6.);
    let mut content = v_flex().w_full().px(18.).pb(20.).gap(11.).child(
        v_flex()
            .p(12.)
            .rounded(10.)
            .gap(6.)
            .bg(t.sidebar_bg)
            .child(text(title).size(14.).weight(600).color(kit.text_primary))
            .child(
                text(if p.busy {
                    l.text("正在同步…", "Syncing…")
                } else if p.active {
                    l.text("链接生效中", "Link active")
                } else {
                    l.text("仅自己可见", "Private")
                })
                .size(12.)
                .color(if p.active {
                    t.status_done_fg
                } else {
                    kit.text_secondary
                }),
            ),
    );
    if let Some(url) = &p.link {
        content = content
            .child(crate::text_wrap::wrapped_text(
                url,
                32,
                12.,
                kit.text_secondary,
                400,
            ))
            .child(line().child(button(
                "link-copy",
                l.text("复制链接", "Copy link"),
                false,
                true,
            )));
        if !p.password.is_empty() {
            content = content.child(
                line()
                    .items_center()
                    .child(text(p.password.clone()).size(13.).color(kit.text_primary))
                    .child(button(
                        "link-copy-pass",
                        l.text("复制密码", "Copy password"),
                        false,
                        false,
                    )),
            );
        }
    } else {
        content = content
            .child(section(l.text("访问权限", "Access")))
            .child(
                line()
                    .child(button("link-view", l.text("只读", "View"), !p.edit, false))
                    .when(doc.kind == "doc", |d| {
                        d.child(button("link-edit", l.text("可编辑", "Edit"), p.edit, false))
                    }),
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
                36,
                12.,
                kit.text_secondary,
                400,
            ))
            .child(section(l.text("有效期", "Expires in")))
            .child(
                line()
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
            )
            .child(line().child(button(
                "link-password",
                if p.protected {
                    l.text("✓ 自动生成访问密码", "✓ Generate password")
                } else {
                    l.text("添加访问密码", "Add password")
                },
                p.protected,
                false,
            )))
            .child(line().child(button(
                "link-create",
                if p.active {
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
    panel = panel.child(
        div().flex_1().min_h(0.).child(
            VScroll::new("link-scroll", p.scroll, content)
                .theme(kit)
                .on_scroll(move |dy, max, _, app| {
                    entity.update(app, |v, c| {
                        v.links.scroll = (v.links.scroll - dy).clamp(0., max);
                        c.notify()
                    })
                }),
        ),
    );
    panel
}
