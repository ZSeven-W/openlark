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

fn size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1048576.)
    } else {
        format!("{:.0} GB", bytes as f64 / 1073741824.)
    }
}
fn glyph(path: &'static str, color: Color) -> icons::SvgIcon {
    icons::SvgIcon::new(
        17.,
        vec![icons::IconLayer::Stroke {
            d: path,
            color,
            width: 1.8,
        }],
    )
}
pub(super) fn sign_out(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    e: Entity<OpenLarkAppView>,
) -> Div {
    let label = view.admin_extras.locale.text("退出登录", "Sign out");
    icons::icon_button(
        "native-sign-out",
        glyph(
            "M10 4H4v16h6 M10 12h11 M16 7l5 5-5 5",
            theme.kit.text_secondary,
        ),
        28.,
        theme.status_rev_bg,
        move |_, _, app| {
            e.update(app, |v, cx| {
                v.web_action = Some("logout");
                cx.notify()
            })
        },
    )
    .a11y_label(label)
    .a11y_role(jian_ui::accesskit::Role::Button)
}

pub(super) fn render(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    width: f32,
    window: &Window,
    cx: &Context<OpenLarkAppView>,
) -> Div {
    let state = &view.hosted;
    let locale = view.admin_extras.locale;
    let tr = |zh: &'static str, en_label: &'static str| locale.text(zh, en_label);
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
    let text_button = |name: &'static str, label: &'static str| {
        let e = entity.clone();
        h_flex()
            .id(name)
            .h(29.)
            .px(7.)
            .rounded(6.)
            .items_center()
            .gap(4.)
            .cursor_pointer()
            .hover(|s| s.bg(theme.active_bg))
            .a11y_label(label)
            .a11y_role(jian_ui::accesskit::Role::Button)
            .on_click(move |_, _, app| {
                e.update(app, |v, cx| {
                    v.web_action = Some(name);
                    cx.notify()
                })
            })
            .child(text(label).size(12.5).weight(500).color(kit.accent))
    };
    let row = |name: &'static str,
               label: &'static str,
               sub: &'static str,
               icon: icons::SvgIcon,
               bg: Color| {
        let e = entity.clone();
        h_flex()
            .w_full()
            .id(format!("account-{name}"))
            .min_h(66.)
            .px(8.)
            .gap(12.)
            .items_center()
            .rounded(9.)
            .cursor_pointer()
            .a11y_label(label)
            .a11y_role(jian_ui::accesskit::Role::Button)
            .hover(|s| s.bg(theme.hover_bg))
            .on_click(move |_, _, app| {
                e.update(app, |v, cx| {
                    if name == "migration" {
                        if let Some(s) = v.admin_extras.settings.as_mut() {
                            s.migration = Some(DesignDraft::new(&Default::default(), cx));
                            if let Some(d) = &mut s.migration {
                                d.for_import = true;
                                let email = if v.hosted.email.is_empty() {
                                    "owner@openlark.local"
                                } else {
                                    &v.hosted.email
                                };
                                cx.update_entity(&d.model, |i, c| {
                                    i.set_value(email);
                                    c.notify()
                                });
                            }
                            s.scroll_y = 0.;
                        }
                    } else {
                        v.web_action = Some(name);
                    }
                    cx.notify()
                })
            })
            .child(
                h_flex()
                    .w(34.)
                    .h(34.)
                    .rounded(10.)
                    .flex_shrink_0()
                    .bg(bg)
                    .items_center()
                    .justify_center()
                    .child(icon),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(0.)
                    .gap(4.)
                    .child(text(label).size(14.).weight(550).color(kit.text_primary))
                    .child(crate::text_wrap::wrapped_text(
                        sub,
                        ((width - 108.) / 6.5).max(24.) as usize,
                        12.,
                        kit.text_secondary,
                        400,
                    )),
            )
            .child(icons::chevron_right(16., kit.text_muted))
    };
    if let Some(draft) = view
        .admin_extras
        .settings
        .as_ref()
        .and_then(|s| s.migration.as_ref())
    {
        let e = entity.clone();
        let caption = tr("新管理员邮箱", "Account");
        return v_flex()
            .w_full()
            .gap(13.)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(action(
                        "back-to-account",
                        tr("返回", "Back"),
                        false,
                        theme,
                        move |_, app| {
                            e.update(app, |v, cx| {
                                if let Some(s) = v.admin_extras.settings.as_mut() {
                                    s.migration = None;
                                    s.scroll_y = 0.
                                }
                                cx.notify()
                            })
                        },
                    ))
                    .child(
                        text(tr("数据迁移", "Data migration"))
                            .size(15.)
                            .weight(600)
                            .color(kit.text_primary),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(10.)
                    .rounded(12.)
                    .p(15.)
                    .bg(theme.sidebar_bg)
                    .child(
                        text(tr("导出云空间", "Export workspace"))
                            .size(14.)
                            .weight(600)
                            .color(kit.text_primary),
                    )
                    .child(crate::text_wrap::wrapped_text(
                        tr(
                            "包含工作区和全部云附件，不含账号凭据。迁移包未加密，请妥善保存。",
                            "Export all documents and files",
                        ),
                        ((width - 36.) / 7.) as usize,
                        12.5,
                        kit.text_secondary,
                        400,
                    ))
                    .child(
                        h_flex()
                            .gap(8.)
                            .child(button("backup", tr("导出迁移包", "Export backup"), true))
                            .child(button("export", tr("仅导出 JSON", "Export copy"), false)),
                    ),
            )
            .child(
                text(tr("导入到自建服务", "Self-hosting"))
                    .size(14.)
                    .weight(600)
                    .color(kit.text_primary),
            )
            .child(crate::text_wrap::wrapped_text(
                tr(
                    "创建独立的数据目录。请为自建服务设置新密码，至少 12 个字符。",
                    "Transfer documents and attachments to your own server",
                ),
                ((width - 10.) / 7.) as usize,
                12.5,
                kit.text_secondary,
                400,
            ))
            .child(
                Input::new("restore-owner", draft.model.clone())
                    .label(caption)
                    .theme(kit),
            )
            .child(
                text(tr("新管理员密码", "Password"))
                    .size(12.5)
                    .color(kit.text_secondary),
            )
            .child(design::key_field(
                draft,
                locale,
                theme,
                entity.clone(),
                window,
                cx,
            ))
            .child(h_flex().child(button("restore", tr("选择迁移包", "Import backup"), true)));
    }
    let user = &view.snapshot.user;
    let mut identity = h_flex()
        .w_full()
        .items_center()
        .gap(14.)
        .py(6.)
        .child(account_avatar(
            "sso-avatar",
            view,
            if width < 400. { 44. } else { 56. },
            theme,
        ))
        .child(
            v_flex()
                .flex_1()
                .min_w(0.)
                .gap(5.)
                .overflow_hidden()
                .child(
                    h_flex()
                        .gap(8.)
                        .items_center()
                        .child(
                            text(user.name.clone())
                                .size(18.)
                                .weight(650)
                                .color(kit.text_primary),
                        )
                        .when(width > 450., |d| {
                            d.child(
                                h_flex()
                                    .px(7.)
                                    .h(20.)
                                    .gap(4.)
                                    .items_center()
                                    .rounded(10.)
                                    .bg(theme.status_done_bg)
                                    .child(icons::check(11., theme.status_done_fg))
                                    .child(
                                        text(tr("已登录", "Signed in"))
                                            .size(11.)
                                            .weight(550)
                                            .color(theme.status_done_fg),
                                    ),
                            )
                        }),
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
        )
        .child(text_button("account", tr("管理账号", "Manage account")));
    if width < 400. {
        identity = identity.child(sign_out(view, theme, entity.clone()));
    }
    let amount = state.used as f32 / state.limit.max(1) as f32;
    let bar = if state.used == 0 {
        0.
    } else {
        ((width - 40.) * amount.min(1.)).max(3.)
    };
    let synced = view.live_sync_status == "已同步";
    let status = if synced {
        tr("已同步", "Synced").to_owned()
    } else {
        view.live_sync_status.clone()
    };
    let space = v_flex()
        .w_full()
        .gap(12.)
        .p(18.)
        .rounded(13.)
        .bg(theme.sidebar_bg)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(8.)
                .child(icons::cloud_check(18., kit.accent))
                .child(
                    text(tr("云空间", "Cloud storage"))
                        .size(14.)
                        .weight(600)
                        .color(kit.text_primary),
                )
                .child(div().flex_1())
                .child(
                    text(size(state.used))
                        .size(14.)
                        .weight(600)
                        .color(kit.text_primary),
                )
                .child(
                    text(format!("/ {}", size(state.limit)))
                        .size(13.)
                        .color(kit.text_secondary),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .h(6.)
                .rounded(3.)
                .bg(kit.border)
                .overflow_hidden()
                .child(div().w(bar).h_full().rounded(3.).bg(if amount >= 0.9 {
                    kit.destructive
                } else {
                    kit.accent
                })),
        )
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(6.)
                .child(div().w(6.).h(6.).rounded(3.).bg(if synced {
                    kit.success
                } else {
                    theme.status_rev_fg
                }))
                .child(text(status).size(12.).color(kit.text_secondary))
                .when(width > 430., |d| {
                    d.child(
                        text(format!(
                            "·  {}",
                            view.server_url.trim_start_matches("https://")
                        ))
                        .size(12.)
                        .color(kit.text_muted),
                    )
                })
                .child(div().flex_1())
                .child(text_button("sync", tr("立即同步", "Sync now"))),
        );
    let mut body = v_flex().w_full().gap(15.).child(identity).child(space);
    if let Some(files) = &state.files {
        body = body.child(
            h_flex()
                .gap(8.0)
                .child(button("upload", tr("上传附件", "Upload"), true))
                .child(button("files", tr("刷新", "Refresh"), false))
                .child(button("hide-files", tr("收起", "Hide"), false)),
        );
        let query = cx.read_entity(&view.attachment_filter).value().trim().to_lowercase();
        if !files.is_empty() {
            body = body.child(h_flex().items_center().gap(8.)
                .child(icons::search(15.,kit.text_secondary))
                .child(text(tr("搜索附件","Search attachments")).size(12.).color(kit.text_secondary))
                .child(div().flex_1().min_w(0.).child(Input::new("hosted-attachment-filter",view.attachment_filter.clone()).theme(kit))));
        }
        if files.is_empty() || !files.iter().any(|(name,_)|name.to_lowercase().contains(&query)) {
            body=body.child(text(if files.is_empty(){tr("暂无附件","No attachments")}else{tr("没有匹配的附件","No matching attachments")}).size(13.).color(kit.text_secondary));
        }
        for (i,(name,size)) in files.iter().enumerate().filter(|(_, (name,_))|name.to_lowercase().contains(&query)) {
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
            v_flex()
                .w_full()
                .child(row(
                    "files",
                    tr("云空间附件", "Attachments"),
                    tr("上传、下载和管理文件", "Upload and download files"),
                    icons::drive(18., kit.accent),
                    theme.active_bg,
                ))
                .child(div().w_full().h(1.).bg(theme.border_subtle))
                .child(row(
                    "migration",
                    tr("数据迁移", "Data migration"),
                    tr(
                        "将文档和附件迁移到自建服务器",
                        "Transfer documents and attachments to your own server",
                    ),
                    glyph("M4 14v5h16v-5 M12 3v11 M7 9l5 5 5-5", theme.memory_accent),
                    theme.memory_soft,
                )),
        );
    }
    body
}
