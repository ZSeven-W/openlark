use super::*;
use crate::icons;
mod inbox;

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
            .p(if self.w < 460. { 14. } else { 20. })
            .gap(13.)
            .border_1()
            .border_color(self.t.kit.border)
            .bg(self.t.surface_card)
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
    fn link(&self, key: &str, label: &str, primary: bool, f: impl Fn(&mut View) + 'static) -> Div {
        controls::link(
            &format!("team-{key}"),
            label,
            primary,
            self.t,
            self.e.clone(),
            move |v, _| f(v),
        )
    }
    fn choice(
        &self,
        key: &str,
        label: &str,
        selected: bool,
        f: impl Fn(&mut View) + 'static,
    ) -> Div {
        self.link(key, label, selected, f)
            .px(10.)
            .when(selected, |d| d.bg(self.t.active_bg))
    }
    fn rule(&self) -> Div {
        div().w_full().h(1.).flex_shrink_0().bg(self.t.kit.border)
    }
    fn banner(&self, icon: icons::SvgIcon, label: &str) -> Div {
        self.row()
            .gap(11.)
            .child(
                h_flex()
                    .w(35.)
                    .h(35.)
                    .rounded(10.)
                    .items_center()
                    .justify_center()
                    .bg(self.t.active_bg)
                    .child(icon),
            )
            .child(div().flex_1().min_w(0.).child(wrapped_text(
                label,
                ((self.w - 110.) / 9.).max(12.) as usize,
                16.,
                self.t.kit.text_primary,
                650,
            )))
    }
    fn back(&self) -> Div {
        self.link(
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
                .child(self.banner(
                    icons::search(18., self.t.kit.accent),
                    self.tr("共享文件夹", "Shared folders"),
                ))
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
                .child(div().flex_1())
                .child(self.link(
                    &format!("read-{doc}"),
                    self.tr("查看", "Open"),
                    true,
                    move |v| action(v, "read", json!({"doc":doc})),
                ));
            d = d.child(
                self.card()
                    .child(
                        self.row()
                            .child(icons::file_kind(&e.kind, 18.))
                            .child(div().flex_1().min_w(0.).child(self.heading(&e.title))),
                    )
                    .child(row),
            )
        }
        d
    }

    fn note(&self, doc: &Preview) -> Div {
        let st = self.state();
        let mut d = self
            .card()
            .child(self.banner(icons::wiki(18., self.t.kit.accent), &doc.title))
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
        if !doc.comments.is_empty() || doc.role.can_comment() {
            d = d.child(self.rule()).child(
                self.row()
                    .child(icons::comment(16., self.t.kit.text_secondary))
                    .child(controls::caption(
                        self.tr("讨论", "Discussion"),
                        14.,
                        620,
                        self.t.kit.text_primary,
                    ))
                    .child(controls::caption(
                        &doc.comments.len().to_string(),
                        12.,
                        500,
                        self.t.kit.text_secondary,
                    )),
            );
        }
        for note in &doc.comments {
            d = d.child(
                self.column()
                    .p(12.)
                    .gap(5.)
                    .rounded(8.)
                    .bg(self.t.surface_subtle)
                    .child(self.detail(&note.author_name))
                    .child(wrapped_text(
                        &note.body,
                        ((self.w - 90.) / 8.).max(14.) as usize,
                        13.,
                        self.t.kit.text_primary,
                        450,
                    )),
            )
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
