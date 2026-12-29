use super::*;
impl Panel<'_> {
    pub(super) fn render(&self) -> Div {
        let s = self.state();
        if let Some(doc) = &s.preview {
            return self.note(doc);
        }
        if s.active.is_some() {
            return self.results();
        }
        let mut first = self.card().id("team-account").child(self.banner(
            icons::network(18., self.t.kit.accent),
            self.tr("团队收件箱", "Team inbox"),
        ));
        if s.list.is_none() {
            first=first.child(self.detail(self.tr(
                "登录后刷新收件箱，用账号 ID 收发邀请。共享范围仅限指定文件夹，接收方确认后生效。",
                "Refresh after signing in. Use your account ID to exchange invitations. Access starts when the recipient accepts.")));
        }
        let desktop = !cfg!(target_arch = "wasm32");
        if desktop && !self.v.web_storage {
            if self.v.server_url.trim().is_empty() || self.v.is_demo() {
                return first.child(self.detail(self.tr(
                    "请先在设置中连接服务器",
                    "Connect a server in Settings first",
                )));
            }
            first = first
                .child(self.detail(&self.v.server_url))
                .child(self.field(
                    CREDENTIAL,
                    self.tr(
                        "当前服务器的个人访问令牌",
                        "Personal access token for this server",
                    ),
                ))
        }
        let mut nav = self.row().child(self.button(
            "refresh",
            self.tr("刷新团队与邀请", "Refresh team inbox"),
            true,
            |v| request(v, json!({"op":"list"})),
        ));
        if desktop && self.v.web_storage {
            nav = nav
                .child(self.link(
                    "resume",
                    self.tr("打开离线草稿", "Open offline draft"),
                    false,
                    |v| request(v, json!({"op":"resume"})),
                ))
                .child(self.link(
                    "forget",
                    self.tr("移除本机副本", "Remove local copy"),
                    false,
                    |v| {
                        if v.workbench.teams.confirmation.as_deref() == Some("forget") {
                            request(v, json!({"op":"forget"}))
                        } else {
                            v.workbench.teams.confirmation = Some("forget".into());
                            v.workbench.status = tr(
                                v,
                                "再次点击以移除离线副本与草稿",
                                "Click again to remove the local copy and draft",
                            )
                            .into();
                        }
                    },
                ))
        }
        if let Some(list) = &s.list {
            let account = list.account.clone();
            first = first.child(
                self.column()
                    .bg(self.t.surface_subtle)
                    .rounded(8.)
                    .p(10.)
                    .child(self.detail(&format!(
                        "{} · {}",
                        self.tr("我的账号 ID", "My account ID"),
                        account
                    ))),
            );
            if self.v.web_storage {
                nav = nav.child(self.link(
                    "copy",
                    self.tr("复制 ID", "Copy ID"),
                    true,
                    move |v| request(v, json!({"op":"copy","account":account})),
                ))
            }
        }
        let mut page = self.column().gap(18.).child(first.child(nav));
        let Some(list) = &s.list else {
            return page.child(self.card().child(self.banner(icons::shield(18.,self.t.kit.accent),self.tr("按文件夹共享","Share by folder")))
                .child(self.detail(self.tr("你可以分别设置只读、评论或编辑权限，也可以限制离线访问和有效期。不会授予管理员权限。","Choose read, comment or edit access. Set an expiry and decide whether to allow offline copies. Invitations never grant administration rights."))));
        };
        let mut tabs = self.row().gap(16.);
        for (outgoing, label) in [
            (false, self.tr("收到的共享", "Shared with me")),
            (true, self.tr("邀请与授权", "Manage sharing")),
        ] {
            let key = if outgoing {
                "team-outgoing"
            } else {
                "team-incoming"
            };
            tabs = tabs.child(controls::tab(
                key,
                label,
                s.outgoing == outgoing,
                self.t,
                self.e.clone(),
                move |v, _| {
                    v.workbench.teams.outgoing = outgoing;
                    v.workbench.teams.confirmation = None;
                    v.workbench.scroll = 0.;
                },
            ));
        }
        page = page.child(self.column().gap(0.).child(tabs).child(self.rule()));
        if s.outgoing {
            page = page.child(self.invite());
        }
        let members = list
            .memberships
            .iter()
            .filter(|m| {
                if s.outgoing {
                    m.owner == list.account && m.workspace == self.v.active_workspace_id
                } else {
                    m.member == list.account
                }
            })
            .collect::<Vec<_>>();
        if members.is_empty() && !s.outgoing {
            return page.child(self.card().child(self.banner(icons::inbox(18.,self.t.kit.accent),self.tr("还没有共享项目","Nothing shared yet")))
               .child(self.detail(self.tr("把上方账号 ID 发给文件夹所有者。收到邀请后，你可以在这里查看权限并决定是否加入。","Give your account ID to the folder owner. You can review the permissions here before accepting.")))
               .child(self.row().child(self.link("start-invite",self.tr("邀请成员","Invite someone"),true,|v|v.workbench.teams.outgoing=true))));
        }
        if s.outgoing && !members.is_empty() {
            page = page.child(self.heading(self.tr("已有授权", "Current grants")));
        }
        for record in members {
            page = page.child(self.membership(record, s.outgoing));
        }
        page
    }

    fn invite(&self) -> Div {
        let state = self.state();
        let folder = self.v.snapshot.docs.iter().find(|d| {
            d.workspace_id == self.v.active_workspace_id
                && Some(d.id) == state.folder
                && d.kind == "folder"
                && !d.trashed
        });
        let mut d = self.card().id("team-invite").child(self.banner(
            icons::share(18., self.t.kit.accent),
            self.tr("邀请成员", "Invite a member"),
        ));
        if self.v.snapshot.docs.iter().all(|d| {
            d.workspace_id != self.v.active_workspace_id || d.trashed || d.kind != "folder"
        }) {
            return d.child(self.detail(self.tr(
                "请先在当前云盘新建文件夹，并等待它同步完成。",
                "Create a folder in this workspace and wait for it to sync.",
            )));
        }
        let choose = self.tr("选择文件夹", "Select folder");
        let title = folder
            .map(|d| d.title.chars().take(15).collect::<String>())
            .unwrap_or_else(|| choose.into());
        d = d
            .child(self.field(
                TARGET,
                self.tr(
                    "对方的账号 ID（自托管也可填邮箱）",
                    "Account ID, or email on self-hosted servers",
                ),
            ))
            .child(
                self.row()
                    .child(self.button("picker", &format!("{title}  ▾"), false, |v| {
                        let s = &mut v.workbench.teams;
                        s.show_picker = !s.show_picker;
                    }))
                    .child(
                        text(self.tr("文件夹包含所有子目录", "Includes subfolders"))
                            .size(12.)
                            .color(self.t.kit.text_secondary),
                    ),
            );
        if state.show_picker {
            let mut picker = self.row();
            for f in self.v.snapshot.docs.iter().filter(|d| {
                !d.trashed && d.kind == "folder" && d.workspace_id == self.v.active_workspace_id
            }) {
                let id = f.id;
                let name = openlark_core::project::path(&self.v.snapshot, id);
                if name.is_empty() {
                    continue;
                }
                let title: String = name.chars().take(18).collect();
                picker = picker.child(self.choice(
                    &format!("folder-{id}"),
                    &format!("{title} · {id}"),
                    Some(id) == state.folder,
                    move |v| {
                        let team = &mut v.workbench.teams;
                        team.folder = Some(id);
                        team.show_picker = false;
                    },
                ))
            }
            d = d.child(picker);
        }
        let mut roles = h_flex().items_center().gap(5.).flex_wrap();
        for (i, r) in [Role::Read, Role::Comment, Role::Edit]
            .into_iter()
            .enumerate()
        {
            roles = roles.child(self.choice(
                &format!("role-{i}"),
                self.role(r),
                r == state.role,
                move |v| v.workbench.teams.role = r,
            ))
        }
        let mut expiry = h_flex().items_center().gap(5.).flex_wrap();
        for days in [1, 7, 30, 90] {
            let selected = if state.days == 0 { 7 } else { state.days };
            expiry = expiry.child(self.choice(
                &format!("days-{days}"),
                &format!("{days} {}", self.tr("天", "days")),
                days == selected,
                move |v| v.workbench.teams.days = days,
            ))
        }
        let offline_label = if state.offline_allowed {
            self.tr("✓ 已允许离线 24 小时", "✓ Offline for 24h")
        } else {
            self.tr("允许离线 24 小时", "Allow offline for 24h")
        };
        let offline = self.choice("offline", offline_label, state.offline_allowed, |v| {
            let s = &mut v.workbench.teams;
            s.offline_allowed = !s.offline_allowed;
        });
        let send = self.button("send", self.tr("发送站内邀请","Send invitation"), true, |v| {
            let member = v.workbench.value(TARGET).trim().to_owned();
            if member.is_empty() {
                v.workbench.status = tr(v,"请输入对方账号 ID","Enter an account ID").into();
                return
            }
            let Some(share)=share(v) else { return };
            request(v,json!({"op":"invite","workspace":v.active_workspace_id,"member":member,"share":share}))
        });
        d.child(self.rule())
          .child(self.row().child(controls::caption(self.tr("访问权限","Access"),13.,560,self.t.kit.text_secondary)).child(roles))
          .child(self.row().child(controls::caption(self.tr("授权期限","Expiry"),13.,560,self.t.kit.text_secondary)).child(expiry))
          .child(self.row().child(offline))
          .child(self.detail(self.tr(
            "离线默认关闭。启用后，断网设备在到期前仍可读取已保存的副本。重新联网时复核授权。",
            "Offline access is off by default. A disconnected device can read a pinned copy until expiry. Access is checked on reconnect."
          )))
          .child(self.row().child(send))
    }

    fn membership(&self, m: &Membership, owner: bool) -> Div {
        let party = if owner { &m.member } else { &m.owner };
        let status = if m.accepted {
            self.tr("已加入", "Joined")
        } else {
            self.tr("待接受", "Pending")
        };
        let mut card = self
            .card()
            .child(self.banner(icons::building(18., self.t.kit.accent), &m.title))
            .child(self.row().child(controls::caption(
                status,
                12.,
                600,
                if m.accepted {
                    self.t.status_done_fg
                } else {
                    self.t.status_rev_fg
                },
            )))
            .child(self.detail(&format!(
                "{} · {party}",
                if owner {
                    self.tr("成员", "Member")
                } else {
                    self.tr("所有者", "Owner")
                }
            )));
        let generation = m.generation;
        for grant in &m.folders {
            let title = format!(
                "{}  ·  {}  ·  {}",
                grant.title,
                self.role(grant.role),
                date(grant.expires)
            );
            card = card.child(
                self.row()
                    .rounded(8.)
                    .p(10.)
                    .bg(self.t.surface_subtle)
                    .child(icons::folder_color(17.))
                    .child(div().min_w(0.).flex_1().child(wrapped_text(
                        &title,
                        ((self.w - 105.) / 8.).max(14.) as usize,
                        13.,
                        self.t.kit.text_primary,
                        500,
                    ))),
            );
            if grant.offline_until > now() {
                card = card.child(self.detail(&format!(
                    "{} {}",
                    self.tr("离线到期", "Offline until"),
                    date(grant.offline_until)
                )))
            }
            if owner && m.folders.len() > 1 {
                let id = m.id.clone();
                let folder = grant.folder;
                card = card.child(self.row().child(self.link(
                    &format!("unshare-{id}-{folder}"),
                    self.tr("收回此文件夹", "Unshare folder"),
                    false,
                    move |v| {
                        request(
                            v,
                            json!({"op":"unshare","id":id,"generation":generation,"folder":folder}),
                        )
                    },
                )));
            }
        }
        let id = m.id.clone();
        let mut actions = self.row();
        if owner {
            actions = actions.child(self.button(
                &format!("grant-{id}"),
                self.tr("应用上方文件夹设置", "Apply folder settings above"),
                false,
                move |v| {
                    let Some(share) = share(v) else { return };
                    request(
                        v,
                        json!({"op":"share","id":id,"generation":generation,"share":share}),
                    )
                },
            ))
        } else {
            let (label, op) = if m.accepted {
                (self.tr("打开共享项目", "Open shared project"), "browse")
            } else {
                (self.tr("接受邀请", "Accept invitation"), "accept")
            };
            actions = actions.child(self.button(&format!("{op}-{id}"), label, true, move |v| {
                request(v, json!({"op":op,"id":id,"generation":generation}))
            }))
        }
        if owner && m.accepted {
            let key = format!("show-returned-{}", m.id);
            if self.state().confirmation.as_deref() == Some(&key) {
                let copies = m.returned(&m.owner, &self.v.snapshot, now());
                if copies.is_empty() {
                    card = card.child(self.detail(self.tr(
                        "暂无已同步的审阅稿，请同步工作区后重试。",
                        "No synced review drafts. Sync this workspace and try again.",
                    )));
                }
                for p in copies {
                    card = card.child(self.returned(m, &p));
                }
            } else {
                actions = actions.child(self.link(
                    &key.clone(),
                    self.tr("查看回交稿", "Returned drafts"),
                    false,
                    move |v| v.workbench.teams.confirmation = Some(key.clone()),
                ));
            }
        }
        let id = m.id.clone();
        let label = if self.state().confirmation.as_ref() == Some(&id) {
            self.tr("确认移除", "Confirm removal")
        } else if owner {
            self.tr("撤销全部访问", "Revoke all access")
        } else if m.accepted {
            self.tr("退出此项目", "Leave project")
        } else {
            self.tr("拒绝邀请", "Decline invitation")
        };
        let op = if owner { "revoke" } else { "leave" };
        card.child(self.rule()).child(actions.child(self.link(
            &format!("{op}-{id}"),
            label,
            false,
            move |v| {
                if v.workbench.teams.confirmation.as_ref() != Some(&id) {
                    v.workbench.teams.confirmation = Some(id.clone());
                } else {
                    request(v, json!({"op":op,"id":id,"generation":generation}))
                }
            },
        )))
    }

    fn returned(&self, m: &Membership, p: &Preview) -> Div {
        let Some(copy) = p.draft.as_ref() else {
            return self.column();
        };
        let mut card = self
            .card()
            .child(self.heading(&format!(
                "{} · v{} · {}",
                p.title, copy.version, copy.author
            )))
            .child(self.detail(&copy.text));
        for c in &p.comments {
            card = card.child(self.detail(&format!("{} · {}", c.author_name, c.body)));
        }
        let key = p.review.clone();
        let id = m.id.clone();
        let generation = m.generation;
        let title = self.tr("审阅稿", "Review draft");
        card.child(controls::button(
            &format!("team-import-{id}-{key}"),
            self.tr("另存为我的文档", "Save as my document"),
            true,
            self.t,
            self.e.clone(),
            move |v, c| {
                let Some(list) = v.workbench.teams.list.as_ref() else {
                    return;
                };
                let Some(current) = list.memberships.iter().find(|r| {
                    r.id == id && r.generation == generation && r.workspace == v.active_workspace_id
                }) else {
                    return;
                };
                let Some(proposal) = current
                    .returned(&list.account, &v.snapshot, now())
                    .into_iter()
                    .find(|a| a.review == key)
                    .and_then(|a| a.draft)
                else {
                    v.workbench.status = tr(
                        v,
                        "审阅稿已变更，请重新核对",
                        "Draft changed. Review it again.",
                    )
                    .into();
                    return;
                };
                let name = format!("{title} · v{}", proposal.version);
                let new_doc =
                    openlark_core::project::add_note(&mut v.snapshot, None, &name, &proposal.text);
                if let Some(meta) = v.snapshot.docs.last_mut() {
                    meta.workspace_id = v.active_workspace_id;
                    if let Some(space) = v
                        .snapshot
                        .workspaces
                        .iter()
                        .find(|ws| ws.id == meta.workspace_id)
                    {
                        meta.location.clone_from(&space.name);
                    }
                }
                v.project_changed(c);
                v.close_project(c);
                v.open_doc(new_doc, c);
            },
        ))
    }
}
