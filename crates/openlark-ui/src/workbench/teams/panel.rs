use super::*;

fn date(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_default()
}

struct Panel<'a> {
    v: &'a View,
    t: OpenLarkTheme,
    e: Entity<View>,
    w: f32,
    win: &'a Window,
}

pub(super) fn render(v: &View, t: OpenLarkTheme, e: Entity<View>, w: f32, win: &Window) -> Div {
    Panel { v, t, e, w, win }.render()
}

impl Panel<'_> {
    fn state(&self) -> &State {
        &self.v.workbench.teams
    }
    fn tr(&self, a: &'static str, b: &'static str) -> &'static str {
        tr(self.v, a, b)
    }
    fn role(&self, r: Role) -> &'static str {
        match r {
            Role::Read => self.tr("只读", "Read"),
            Role::Comment => self.tr("可评论", "Comment"),
            Role::Edit => self.tr("可编辑", "Edit"),
        }
    }
    fn row(&self) -> Div {
        h_flex()
            .w_full()
            .flex_shrink_0()
            .gap(8.)
            .items_center()
            .flex_wrap()
    }
    fn column(&self) -> Div {
        v_flex().w_full().flex_shrink_0().gap(10.)
    }
    fn card(&self) -> Div {
        self.column()
            .rounded(12.)
            .p(16.)
            .border_1()
            .border_color(self.t.border_subtle)
            .bg(self.t.kit.surface)
    }
    fn heading(&self, s: &str) -> Div {
        wrapped_text(
            s,
            ((self.w - 56.) / 9.).max(16.) as usize,
            15.,
            self.t.kit.text_primary,
            650,
        )
    }
    fn detail(&self, s: &str) -> Div {
        wrapped_text(
            s,
            ((self.w - 56.) / 7.5).max(16.) as usize,
            12.5,
            self.t.kit.text_secondary,
            450,
        )
    }
    fn field(&self, key: &str, label: &str) -> Div {
        controls::input(key, label, self.t, self.e.clone(), self.win, self.v)
    }
    fn button(
        &self,
        key: &str,
        label: &str,
        primary: bool,
        f: impl Fn(&mut View) + 'static,
    ) -> Div {
        controls::button(
            &format!("team-{key}"),
            label,
            primary,
            self.t,
            self.e.clone(),
            move |v, _| f(v),
        )
    }
    fn render(&self) -> Div {
        let s = self.state();
        if let Some(doc) = &s.preview {
            return self.note(doc);
        }
        if s.active.is_some() {
            return self.results();
        }
        let mut first=self.card().id("team-account")
            .child(self.heading(self.tr("通过账号共享项目","Share with an account")))
            .child(self.detail(self.tr(
                "成员需登录并接受邀请。共享仅限选中的文件夹，不会授予实例管理员权限。",
                "Members must sign in and accept. Folder grants never confer instance administration.")));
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
                .child(self.button(
                    "resume",
                    self.tr("打开离线草稿", "Open offline draft"),
                    false,
                    |v| request(v, json!({"op":"resume"})),
                ))
                .child(self.button(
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
            first = first.child(self.detail(&format!(
                "{} · {}",
                self.tr("我的账号 ID", "My account ID"),
                account
            )));
            if self.v.web_storage {
                nav = nav.child(self.button(
                    "copy",
                    self.tr("复制 ID", "Copy ID"),
                    false,
                    move |v| request(v, json!({"op":"copy","account":account})),
                ))
            }
        }
        let mut page = self.column().child(first.child(nav));
        let Some(list) = &s.list else {
            return page.child(self.card().child(self.heading(self.tr("先刷新，再交换账号 ID","Refresh to exchange account IDs")))
                .child(self.detail(self.tr(
                    "双方打开团队收件箱。文件夹所有者输入对方的账号 ID 发出站内邀请，接收方可在此接受或拒绝。",
                    "Both people open the team inbox. The folder owner sends an in-app invitation by account ID. The recipient accepts or declines here."))));
        };
        let incoming: Vec<_> = list
            .memberships
            .iter()
            .filter(|m| m.member == list.account)
            .collect();
        if !incoming.is_empty() {
            page = page.child(
                self.heading(self.tr("收到的邀请与共享", "Invitations and shared projects")),
            );
            for record in incoming {
                page = page.child(self.membership(record, false))
            }
        }
        page = page.child(self.invite());
        for record in list
            .memberships
            .iter()
            .filter(|m| m.owner == list.account && m.workspace == self.v.active_workspace_id)
        {
            page = page.child(self.membership(record, true))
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
        let mut d = self.card().id("team-invite").child(
            self.heading(self.tr("邀请成员 · 文件夹授权", "Invite a member · folder access")),
        );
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
                picker = picker.child(self.button(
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
        let mut roles = self.row();
        for (i, r) in [Role::Read, Role::Comment, Role::Edit]
            .into_iter()
            .enumerate()
        {
            roles = roles.child(self.button(
                &format!("role-{i}"),
                self.role(r),
                r == state.role,
                move |v| v.workbench.teams.role = r,
            ))
        }
        let mut expiry = self.row();
        for days in [1, 7, 30, 90] {
            let selected = if state.days == 0 { 7 } else { state.days };
            expiry = expiry.child(self.button(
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
        let offline = self.button("offline", offline_label, state.offline_allowed, |v| {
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
        d.child(roles)
          .child(expiry)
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
            .child(self.heading(&format!("{} · {status}", m.title)))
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
            card = card.child(self.detail(&title));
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
                card = card.child(self.row().child(self.button(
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
                actions = actions.child(self.button(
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
        card.child(
            actions.child(self.button(&format!("{op}-{id}"), label, false, move |v| {
                if v.workbench.teams.confirmation.as_ref() != Some(&id) {
                    v.workbench.teams.confirmation = Some(id.clone());
                } else {
                    request(v, json!({"op":op,"id":id,"generation":generation}))
                }
            })),
        )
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

    fn back(&self) -> Div {
        self.button(
            "back",
            self.tr("返回团队", "Back to team"),
            false,
            |v| {
                clear_selection(v);
                v.workbench.scroll = 0.;
                request(v, json!({"op":"list"}))
            },
        )
    }

    fn results(&self) -> Div {
        let mut d = self.column().child(
            self.card()
                .child(self.heading(self.tr("共享文件夹", "Shared folders")))
                .child(self.field(
                    QUERY,
                    self.tr("搜索标题和文档正文", "Search titles and document text"),
                ))
                .child(
                    self.row()
                        .child(self.button("find", self.tr("搜索", "Search"), true, |v| {
                            action(v, "browse", json!({"query":v.workbench.value(QUERY)}))
                        }))
                        .child(self.back()),
                ),
        );
        if self.state().entries.is_empty() {
            return d
                .child(self.detail(self.tr("未找到可访问的文件", "No accessible files found")));
        }
        for e in &self.state().entries {
            let doc = e.id;
            let row = self
                .row()
                .child(
                    text(format!("{} · {}", e.kind, self.role(e.role)))
                        .size(12.)
                        .color(self.t.kit.text_secondary),
                )
                .child(self.button(
                    &format!("read-{doc}"),
                    self.tr("查看", "Open"),
                    false,
                    move |v| action(v, "read", json!({"doc":doc})),
                ));
            d = d.child(self.card().child(self.heading(&e.title)).child(row))
        }
        d
    }

    fn note(&self, doc: &Preview) -> Div {
        let st = self.state();
        let mut d = self
            .card()
            .child(self.heading(&doc.title))
            .child(self.detail(&format!(
                "{} · v{} · {}",
                self.role(doc.role),
                doc.revision,
                date(doc.expires)
            )));
        if let Some(copy) = &doc.draft {
            d=d.child(self.detail(self.tr(
                "已核对工作室公开版 · 下方是原文。修订与评论仅限当前共享文件夹，修订另存，不改动原件。",
                "Verified Studio text below. A separate review draft and its comments stay in this shared folder.",
            )));
            if copy.version > 0 {
                d = d.child(self.heading(&format!(
                    "{} · v{} · {}",
                    self.tr("审阅稿", "Review draft"),
                    copy.version,
                    copy.author
                )));
                if !copy.writable {
                    d = d.child(self.detail(&copy.text));
                }
            }
        } else if !doc.review.is_empty() {
            d = d.child(self.detail(self.tr(
                "结构摘要 · 同一共享文件夹的审阅者可讨论当前版本，原文件保持不变。",
                "Structure only. Reviewers in this shared folder discuss this revision without changing the source.",
            )));
        }
        if st.offline {
            d = d.child(self.detail(self.tr(
                "仅限本机。联网后请重新打开草稿以复核权限和文档版本。",
                "Local only. Reopen the draft online to verify access and revision.",
            )));
        }
        d = d.child(self.field(QUERY, self.tr("在当前文档内搜索", "Find in this document")));
        let needle = self.v.workbench.value(QUERY).trim().to_lowercase();
        let hits: Vec<_> = st
            .index
            .iter()
            .filter(|line| needle.is_empty() || line.folded.contains(&needle))
            .collect();
        let page = st.page.min(hits.len().saturating_sub(1) / 14);
        let mut excerpt = self.column().bg(self.t.surface_subtle).p(12.).rounded(8.);
        for line in hits.iter().skip(14 * page).take(14) {
            excerpt = excerpt.child(self.detail(&format!("{}　{}", line.row, line.body)))
        }
        if hits.is_empty() {
            excerpt = excerpt
                .child(self.detail(self.tr("当前没有匹配内容", "No matches in this document")));
        }
        d = d.child(excerpt);
        if hits.len() > 14 {
            d = d.child(
                self.row()
                    .child(
                        self.button("prev", self.tr("上一页", "Previous"), false, move |v| {
                            v.workbench.teams.page = page.saturating_sub(1)
                        }),
                    )
                    .child(
                        text(format!("{} / {}", page + 1, hits.len().div_ceil(14)))
                            .size(12.)
                            .color(self.t.kit.text_secondary),
                    )
                    .child(
                        self.button("next", self.tr("下一页", "Next"), false, move |v| {
                            v.workbench.teams.page = page + 1
                        }),
                    ),
            )
        }
        if let Some(stale) = &st.stale {
            d = d
                .child(self.heading(self.tr(
                    "本机草稿与原文版本不同，请人工合并",
                    "Local draft is stale. Merge manually.",
                )))
                .child(self.detail(stale));
        }
        let mut actions = self.row().child(self.back());
        if doc.draft.as_ref().is_some_and(|c| c.writable) && !st.offline {
            d = d
                .child(self.heading(self.tr("修订审阅稿", "Edit review draft")))
                .child(self.detail(self.tr(
                    "纯文本，最多 32 KB。回交后进入下一轮讨论。",
                    "Plain text up to 32 KB. A new draft starts a new discussion.",
                )))
                .child(controls::field(
                    BODY,
                    "",
                    self.t,
                    self.e.clone(),
                    self.win,
                    self.v,
                    Some(((self.w - 56.).max(176.), 7)),
                ));
            actions = actions.child(self.button(
                "propose",
                self.tr("回交独立审阅稿", "Return review draft"),
                true,
                |v| {
                    let body = v.workbench.value(BODY);
                    if body.trim().is_empty()
                        || body.len() > 32768
                        || !openlark_core::hub::studio::safe_display(body)
                    {
                        v.workbench.status = tr(
                            v,
                            "请移除链接、附件或受限标记，仅提交纯文本",
                            "Remove links and restricted markers. Submit plain text only.",
                        )
                        .into();
                        return;
                    }
                    if v.workbench
                        .teams
                        .preview
                        .as_ref()
                        .and_then(|p| p.draft.as_ref())
                        .is_some_and(|d| d.text.trim() == body.trim())
                    {
                        v.workbench.status = tr(v, "请先修改审阅稿", "Edit the draft first").into();
                        return;
                    }
                    action(v, "propose", json!({"body":body}))
                },
            ));
        }
        if doc.role.can_edit() {
            d = d.child(controls::field(
                BODY,
                "Markdown",
                self.t,
                self.e.clone(),
                self.win,
                self.v,
                Some(((self.w - 56.).max(176.), 7)),
            ));
            if !st.offline {
                actions = actions.child(self.button(
                    "save",
                    self.tr("保存修改", "Save changes"),
                    true,
                    |v| action(v, "edit", json!({"body":v.workbench.value(BODY)})),
                ))
            }
        }
        if !cfg!(target_arch = "wasm32") && self.v.web_storage && doc.offline_until > now() {
            if !st.offline && !st.pin_saved {
                actions = actions.child(self.button(
                    "pin",
                    self.tr("替换本机离线副本", "Replace local copy"),
                    false,
                    |v| action(v, "pin", json!({})),
                ))
            }
            if st.pin_saved && doc.role.can_edit() {
                actions = actions.child(self.button(
                    "draft",
                    self.tr("保存本机草稿", "Save local draft"),
                    false,
                    |v| action(v, "draft", json!({"body":v.workbench.value(BODY)})),
                ))
            }
        }
        d = d.child(actions);
        for note in &doc.comments {
            d = d.child(self.detail(&format!("{} · {}", note.author_name, note.body)))
        }
        if !st.offline && doc.role.can_comment() {
            d = d
                .child(self.field(COMMENT, self.tr("写下评论", "Add a comment")))
                .child(self.row().child(self.button(
                    "comment",
                    self.tr("发送评论", "Post comment"),
                    false,
                    |v| action(v, "comment", json!({"body":v.workbench.value(COMMENT)})),
                )))
        }
        d
    }
}

fn share(v: &mut View) -> Option<Value> {
    let s = &v.workbench.teams;
    let Some(folder) = s.folder else {
        v.workbench.status = tr(v, "请先选择文件夹", "Choose a folder first").into();
        return None;
    };
    Some(
        json!({"folder":folder,"role":s.role,"days":if s.days==0 {7}else{s.days},"offline":s.offline_allowed}),
    )
}
