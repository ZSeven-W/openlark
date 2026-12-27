use super::{
    widgets::{day, Panel},
    *,
};
use openlark_core::{automation::task_from_feedback, delivery::Decision, project::today};

fn make_task(v: &mut App, id: &str, cx: &mut Context<App>) {
    let Some(d) = v.workbench.delivery.details.as_ref() else {
        return;
    };
    let Some(item) = d.record.feedback.iter().find(|f| f.id == id) else {
        return;
    };
    let Some((m, field)) = d
        .record
        .edition(item.version)
        .and_then(|e| e.content.target(&item.anchor))
    else {
        return;
    };
    let Some(meta) =
        v.snapshot.docs.iter().find(|doc| {
            doc.id == m.doc && !doc.trashed && doc.workspace_id == v.active_workspace_id
        })
    else {
        v.workbench.status = tr(
            v,
            "当前工作区无法读取原材料",
            "Source unavailable in this workspace.",
        )
        .into();
        return;
    };
    let project = meta.workspace_id;
    let body = format!(
        "V{} · {} · {} · {}",
        item.version, m.title, field.label, item.text
    );
    match task_from_feedback(&mut v.snapshot, project, m.doc, &item.id, &body, &today()) {
        Ok(_) => {
            v.project_changed(cx);
            v.workbench.status = tr(
                v,
                "已加入客户反馈任务表，重复操作不会新增任务。",
                "Added to the feedback board. Repeating this action will not duplicate the task.",
            )
            .into();
        }
        Err(err) => v.workbench.status = err,
    }
}
fn show_version(v: &mut App, version: u32, page: usize) {
    v.workbench.delivery.version = version;
    v.workbench.delivery.preview_page = page;
    mode(v, Mode::Version)
}
fn summary_state(panel: &Panel<'_>, entry: &Listing) -> String {
    let availability = if let Some(when) = entry.revoked {
        format!("{} {}", panel.tr("已撤销", "Revoked"), day(when))
    } else {
        format!("{} {}", panel.tr("到期", "Expires"), day(entry.expires))
    };
    format!(
        "V{}   ·   {} {}   ·   {} {}   ·   {}",
        entry.version,
        entry.visits,
        panel.tr("次打开", "opens"),
        entry.pending,
        panel.tr("待处理", "pending"),
        availability
    )
}
impl Panel<'_> {
    pub(super) fn manage(&self) -> Div {
        let s = self.state();
        let mut list = self.column().child(
            self.row()
                .child(self.button(
                    "refresh-list",
                    self.tr("刷新列表", "Refresh"),
                    false,
                    |v, _| request(v, "list", json!({})),
                ))
                .child(self.badge(&format!(
                    "{} {}",
                    s.listings.len(),
                    self.tr("条记录", "deliveries")
                ))),
        );
        if s.listings.is_empty() {
            return list.child(
                self.card()
                    .child(self.heading(self.tr("暂无交付", "No deliveries yet")))
                    .child(self.caption(self.tr(
                        "新建交付，逐项挑选允许客户看到的内容。",
                        "Create a delivery and select each value that may be shown.",
                    ))),
            );
        }
        if s.listings.len() > PER_PAGE {
            list = list.child(
                self.pager("releases", s.listings.len(), s.delivery_page, |s, p| {
                    s.delivery_page = p
                }),
            );
        }
        for (i, entry) in s
            .listings
            .iter()
            .enumerate()
            .skip(s.delivery_page * PER_PAGE)
            .take(PER_PAGE)
        {
            let id = entry.id.clone();
            let row = self
                .card()
                .child(self.heading(&entry.title))
                .child(self.body(&entry.client))
                .child(self.caption(&summary_state(self, entry)))
                .child(self.button(
                    &format!("open-{i}"),
                    self.tr("查看交付", "Details"),
                    entry.pending > 0,
                    move |v, _| request(v, "inspect", json!({"id":id})),
                ));
            list = list.child(row);
        }
        list
    }
    pub(super) fn inspect(&self) -> Div {
        let s = self.state();
        let Some(d) = s.details.as_ref() else {
            return self.manage();
        };
        let entry = &d.entry;
        let mut pane = self.column().child(
            self.card()
                .bg(self.t.active_bg)
                .child(self.heading(&entry.title))
                .child(self.body(&entry.client))
                .child(self.caption(&summary_state(self, entry))),
        );
        let mut actions = self
            .row()
            .child(self.button(
                "refresh",
                self.tr("刷新反馈", "Refresh"),
                false,
                |v, _| refresh(v),
            ))
            .child(self.button(
                "feedback",
                &format!("{} · {}", self.tr("客户反馈", "Review"), entry.pending),
                s.mode == Mode::Review,
                |v, _| mode(v, Mode::Review),
            ));
        if d.token.is_some() {
            actions = actions.child(self.button(
                "copy",
                self.tr("复制客户链接", "Copy link"),
                true,
                |v, _| {
                    if let Some(token) = v
                        .workbench
                        .delivery
                        .details
                        .as_ref()
                        .and_then(|d| d.token.clone())
                    {
                        request(v, "copy", json!({"token":token}))
                    }
                },
            ));
        }
        pane = pane.child(actions);
        if s.mode == Mode::Review {
            return pane.child(self.feedback(d));
        }
        if matches!(s.mode, Mode::Revoke | Mode::Clear) {
            let clear = s.mode == Mode::Clear;
            let label = if clear {
                self.tr("永久清空交付副本与批注？此操作无法撤销。仅保留撤销记录和原始工作区。","Permanently clear all copies and feedback? Only the audit entry and source workspace will remain.")
            } else {
                self.tr("确认撤销此客户的访问？全部版本和附件链接将失效。已下载的文件无法收回。","Revoke all editions and file access? Already downloaded copies cannot be recalled.")
            };
            let id = entry.id.clone();
            return pane.child(
                self.card().child(self.heading(label)).child(
                    self.row()
                        .child(
                            self.button("cancel", self.tr("取消", "Cancel"), false, |v, _| {
                                mode(v, Mode::Inspect)
                            }),
                        )
                        .child(self.button(
                            "confirm",
                            if clear {
                                self.tr("永久清空", "Clear permanently")
                            } else {
                                self.tr("确认撤销", "Revoke")
                            },
                            true,
                            move |v, _| {
                                request(v, if clear { "clear" } else { "revoke" }, json!({"id":id}))
                            },
                        )),
                ),
            );
        }
        let active = d.token.is_some();
        let mut controls = self.row();
        if active {
            controls = controls
                .child(self.button(
                    "revise",
                    self.tr("发布新版", "New edition"),
                    false,
                    |v, _| revise(v),
                ))
                .child(self.badge(if entry.downloads {
                    self.tr("附件可下载", "Downloads on")
                } else {
                    self.tr("附件不可下载", "Downloads off")
                }));
        }
        if entry.revoked.is_none() {
            controls = controls.child(self.button(
                "revoke",
                self.tr("撤销访问", "Revoke access"),
                false,
                |v, _| mode(v, Mode::Revoke),
            ));
        } else if d
            .record
            .editions
            .last()
            .is_some_and(|e| !e.content.materials.is_empty())
        {
            controls = controls.child(self.button(
                "clear",
                self.tr("清空已撤销副本", "Clear copies"),
                false,
                |v, _| mode(v, Mode::Clear),
            ));
        } else {
            return pane.child(self.caption(self.tr("副本已清空。", "Copies cleared.")));
        }
        pane = pane
            .child(controls)
            .child(self.heading(self.tr("固定版本", "Pinned editions")));
        let mut versions = self.row();
        for release in d.record.editions.iter().rev() {
            let number = release.version;
            let accessible = active && number >= d.record.public_from;
            let label = format!(
                "V{} · {}",
                number,
                if accessible {
                    self.tr("客户可见", "Visible")
                } else {
                    self.tr("仅内部", "Internal")
                }
            );
            versions = versions.child(self.button(
                &format!("version-{number}"),
                &label,
                number == s.version,
                move |v, _| show_version(v, number, 0),
            ));
        }
        pane = pane.child(versions);
        if let Some(edition) = d.record.edition(s.version) {
            let mut public = edition.content.clone();
            if !entry.downloads {
                public.files.clear();
            }
            pane = pane
                .child(self.caption(&day(edition.published)))
                .child(self.contents(&public));
        }
        pane
    }
    fn feedback(&self, d: &Details) -> Div {
        let s = self.state();
        let reviews = &d.record.feedback;
        let mut pane = self.column().child(self.row().child(self.button(
            "back",
            self.tr("返回各版本", "View editions"),
            false,
            |v, _| mode(v, Mode::Inspect),
        )));
        if reviews.is_empty() {
            return pane
                .child(self.caption(self.tr("尚无批注或审批。", "No feedback or decisions yet.")));
        }
        if reviews.len() > PER_PAGE {
            pane = pane.child(self.pager("reviews", reviews.len(), s.review_page, |s, p| {
                s.review_page = p
            }));
        }
        for (i, feedback) in reviews
            .iter()
            .rev()
            .enumerate()
            .skip(s.review_page * PER_PAGE)
            .take(PER_PAGE)
        {
            let version = feedback.version;
            let Some(e) = d.record.edition(version) else {
                continue;
            };
            let Some((m, f)) = e.content.target(&feedback.anchor) else {
                continue;
            };
            let at = e
                .content
                .materials
                .iter()
                .take(feedback.anchor.page)
                .map(|m| m.fields.len())
                .sum::<usize>()
                + feedback.anchor.field;
            let decision = match feedback.decision {
                Decision::Approve => self.tr("确认", "Approved"),
                Decision::Comment => self.tr("批注", "Comment"),
                Decision::Return => self.tr("退回修改", "Changes requested"),
            };
            let point = feedback
                .anchor
                .point
                .map(|[x, y]| format!("  ({x}%, {y}%)"))
                .unwrap_or_default();
            let mut card = self
                .card()
                .child(self.badge(&format!("{decision} · V{version}")))
                .child(self.heading(&format!("{} · {}{}", m.title, f.label, point)))
                .child(self.caption(&day(feedback.created)))
                .child(self.caption(&format!("“{}”", f.text)))
                .when(!feedback.text.is_empty(), |d| {
                    d.child(self.body(&feedback.text))
                });
            let mut row = self.row().child(self.button(
                &format!("jump-{i}"),
                self.tr("查看原版", "View source"),
                false,
                move |v, _| show_version(v, version, at / PER_PAGE),
            ));
            if !feedback.resolved {
                let comment = feedback.id.clone();
                if feedback.decision != Decision::Approve {
                    row = row.child(self.button(
                        &format!("task-{i}"),
                        self.tr("将批注转为任务", "Create task"),
                        true,
                        move |v, cx| make_task(v, &comment, cx),
                    ));
                }
                let data = json!({"id":d.entry.id,"event":feedback.id});
                row = row.child(self.button(
                    &format!("resolve-{i}"),
                    self.tr("标记处理", "Resolve"),
                    false,
                    move |v, _| request(v, "resolve", data.clone()),
                ));
            } else {
                row = row.child(self.badge(self.tr("已处理", "Resolved")));
            }
            card = card.child(row);
            pane = pane.child(card);
        }
        pane
    }
}
