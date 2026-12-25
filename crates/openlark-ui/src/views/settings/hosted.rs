use super::*;

#[derive(Default)]
pub struct HostedPanel {
    pub photo: Option<(u64, std::sync::Arc<[u8]>)>,
    pub email: String,
    pub used: u64,
    pub limit: u64,
    pub files: Option<Vec<(String, u64)>>,
    pub file_action: Option<(usize, bool)>,
}

pub(super) fn render(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let state = &view.hosted;
    let en = view.admin_extras.locale == Locale::EnUs;
    let tr = |zh: &'static str, en_label: &'static str| if en { en_label } else { zh };
    let kit = theme.kit;
    let button = |name: &'static str, label: &'static str, primary| {
        let e = entity.clone();
        action(name, label, primary, theme, move |_, app| {
            e.update(app, |v, cx| {
                v.web_action = Some(name);
                cx.notify()
            })
        })
    };
    let user = &view.snapshot.user;
    let mut body = v_flex()
        .w_full()
        .gap(16.0)
        .child(
            h_flex()
                .items_center()
                .gap(12.0)
                .child(account_avatar("sso-avatar", view, 46.0, theme))
                .child(
                    v_flex()
                        .gap(5.0)
                        .child(
                            text(user.name.clone())
                                .size(18.0)
                                .weight(600)
                                .color(kit.text_primary),
                        )
                        .child(
                            text(if state.email.is_empty() {
                                "ZSeven SSO".into()
                            } else {
                                format!("ZSeven SSO  ·  {}", state.email)
                            })
                            .size(12.5)
                            .color(kit.text_secondary),
                        ),
                ),
        )
        .child(
            v_flex()
                .gap(8.0)
                .p(16.0)
                .bg(theme.sidebar_bg)
                .rounded(10.0)
                .child(
                    h_flex()
                        .gap(8.0)
                        .items_center()
                        .child(icons::cloud_check(17.0, kit.accent))
                        .child(
                            text(view.server_url.clone())
                                .size(13.0)
                                .weight(500)
                                .color(kit.text_primary),
                        ),
                )
                .child(
                    text(format!(
                        "{:.2} MB / {:.0} GB  ·  {}",
                        state.used as f64 / 1048576.,
                        state.limit as f64 / 1073741824.,
                        view.live_sync_status
                    ))
                    .size(13.0)
                    .color(kit.text_secondary),
                ),
        )
        .child(
            h_flex()
                .gap(10.0)
                .child(button("account", tr("管理账号", "Account"), true))
                .child(button("logout", tr("退出登录", "Sign out"), false)),
        );
    if let Some(files) = &state.files {
        body = body.child(
            h_flex()
                .gap(8.0)
                .child(button("upload", tr("上传附件", "Upload"), true))
                .child(button("files", tr("刷新", "Refresh"), false))
                .child(button("hide-files", tr("收起", "Hide"), false)),
        );
        if files.is_empty() {
            body = body.child(
                text(tr("暂无附件", "No attachments"))
                    .size(13.0)
                    .color(kit.text_secondary),
            );
        }
        for (i, (name, size)) in files.iter().enumerate() {
            let file_button = |remove: bool| {
                let e = entity.clone();
                h_flex()
                    .id(format!("hosted-file-{i}-{remove}"))
                    .h(30.)
                    .px(8.)
                    .items_center()
                    .rounded(6.)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e.update(app, |v, cx| {
                            v.hosted.file_action = Some((i, remove));
                            cx.notify()
                        })
                    })
                    .child(
                        text(if remove {
                            tr("删除", "Delete")
                        } else {
                            tr("下载", "Download")
                        })
                        .size(13.)
                        .color(if remove {
                            kit.destructive
                        } else {
                            kit.accent
                        }),
                    )
            };
            body = body.child(
                h_flex()
                    .w_full()
                    .gap(8.)
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w(0.)
                            .overflow_hidden()
                            .child(text(name.clone()).size(13.).color(kit.text_primary)),
                    )
                    .child(
                        text(format!("{:.1} KB", *size as f64 / 1024.))
                            .size(12.)
                            .color(kit.text_secondary),
                    )
                    .child(file_button(false))
                    .child(file_button(true)),
            );
        }
    } else {
        body = body.child(
            h_flex()
                .gap(8.0)
                .child(button("files", tr("云空间附件", "Files"), false))
                .child(button("sync", tr("同步", "Sync"), false))
                .child(button("export", tr("导出副本", "Export"), false)),
        );
    }
    body
}
