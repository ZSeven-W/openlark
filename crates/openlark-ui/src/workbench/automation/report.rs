use super::*;

impl Ui<'_> {
    pub(super) fn reports(&self) -> Div {
        let sc = self.scope;
        let automatic = a::Ledger::read(&self.v.snapshot)
            .ok()
            .and_then(|l| l.recurring.get(&sc.key()).cloned());
        let enabled = automatic.is_some();
        let mut root = self
            .card()
            .child(
                self.row()
                    .child(self.button(
                        "automatic",
                        if enabled {
                            self.tr("停止自动归档", "Disable auto-archive")
                        } else {
                            self.tr("每周一自动归档", "Archive each Monday")
                        },
                        enabled,
                        move |v, c| {
                            let result = a::schedule_reports(
                                &mut v.snapshot,
                                sc,
                                !enabled,
                                &project::today(),
                            )
                            .map(|_| "周期设置已更新 / Recurrence changed".into());
                            run(v, c, result)
                        },
                    ))
                    .child(
                        text(automatic.map(|item| item.next).unwrap_or_default())
                            .size(12.)
                            .color(self.t.kit.text_secondary),
                    ),
            )
            .child(self.caption(self.tr(
                "运行期间自动汇总上周，错过时下次打开补跑一期。",
                "Archives last week while running. A missed report is created on the next launch.",
            )))
            .child(self.title(self.tr(
                "按周汇总 · 往期不随任务修改",
                "Weekly reports · frozen after creation",
            )))
            .child(self.input(
                "asof",
                self.tr(
                    "截至日期 YYYY-MM-DD，默认今天",
                    "Report through YYYY-MM-DD (today by default)",
                ),
            ))
            .child(self.row().child(self.button(
                "preview-week",
                self.tr("生成预览", "Preview"),
                true,
                move |v, _| {
                    let mut day = v.workbench.value("automation-asof").trim().to_owned();
                    if day.is_empty() {
                        day = project::today()
                    }
                    match a::weekly_preview(&v.snapshot, sc, &day) {
                        Ok((_, report)) => v.workbench.automation.report = Some((day, report)),
                        Err(e) => v.workbench.status = e,
                    }
                },
            )));
        if let Some((_, report)) = &self.state.report {
            root = root
                .child(self.caption(report))
                .child(self.row().child(self.button(
                    "weekly-save",
                    self.tr("归档本期", "Archive week"),
                    true,
                    move |v, c| {
                        if let Some((date, text)) = v.workbench.automation.report.take() {
                            match a::weekly(&mut v.snapshot, sc, &date, &text) {
                                Ok(id) => {
                                    v.project_changed(c);
                                    v.close_project(c);
                                    v.open_doc(id, c)
                                }
                                Err(e) => v.workbench.status = e,
                            }
                        }
                    },
                )));
        }
        let mut card = self
            .card()
            .child(self.title(self.tr(
                "模板只保留结构、依赖、引用和提醒",
                "Template structure, dependencies, links and reminders",
            )))
            .child(self.caption(self.tr(
                "新项目不继承旧文件名、正文、任务内容、权限或负责人。",
                "Old filenames, content, permissions and owners are excluded.",
            )))
            .child(self.input("template-name", self.tr("模板名称", "Template name")));
        let mut choices = self.row();
        for d in self
            .v
            .snapshot
            .docs
            .iter()
            .filter(|d| {
                sc.contains(&self.v.snapshot, d.id)
                    && matches!(
                        d.kind.as_str(),
                        "doc" | "sheet" | "base" | "slides" | "board"
                    )
            })
            .take(100)
        {
            let id = d.id;
            choices = choices.child(self.button(
                &format!("template-{id}"),
                &trim(&d.title, 16),
                self.state.templates.contains(&id),
                move |v, _| {
                    let items = &mut v.workbench.automation.templates;
                    if !items.remove(&id) {
                        items.insert(id);
                    }
                },
            ));
        }
        card = card.child(choices).child(self.row().child(self.button(
            "save-template",
            self.tr("保存模板", "Save template"),
            false,
            move |v, c| {
                let ids = v
                    .workbench
                    .automation
                    .templates
                    .iter()
                    .copied()
                    .collect::<Vec<_>>();
                let label = v.workbench.value("automation-template-name").to_owned();
                let result = a::save_template(&mut v.snapshot, sc, &ids, &label, &project::today())
                    .map(|_| "已保存 / Saved".into());
                run(v, c, result)
            },
        )));
        if let Ok(l) = a::Ledger::read(&self.v.snapshot) {
            if !l.templates.is_empty() {
                card = card.child(self.input(
                    "new-folder",
                    self.tr("新项目文件夹名称", "New project name"),
                ));
            }
            for (i, t) in l.templates.into_iter().enumerate() {
                card = card
                    .child(self.title(&format!("{} · {}", t.label, t.size())))
                    .child(self.row().child(self.button(
                        &format!("use-{i}"),
                        self.tr("创建新项目", "Create project"),
                        true,
                        move |v, c| {
                            let folder = v.workbench.value("automation-new-folder").to_string();
                            match a::use_template(
                                &mut v.snapshot,
                                sc,
                                &t.label,
                                &folder,
                                &project::today(),
                            ) {
                                Ok(next) => {
                                    switch(v, next);
                                    v.project_changed(c)
                                }
                                Err(e) => v.workbench.status = e,
                            }
                        },
                    )));
            }
        }
        self.column().child(root).child(card)
    }

    pub(super) fn inbox(&self) -> Div {
        let sc = self.scope;
        let state = self.state;
        let filter = (!state.show_all).then_some(sc);
        let today = project::today();
        let rows = match a::inbox(&self.v.snapshot, filter, &today) {
            Ok(rows) => rows,
            Err(e) => return self.caption(&e),
        };
        let mut root = self.column().child(
            self.row()
                .child(self.button(
                    "all",
                    self.tr("跨项目", "All projects"),
                    state.show_all,
                    |v, _| {
                        let a = &mut v.workbench.automation;
                        a.show_all = !a.show_all;
                        a.selected.clear()
                    },
                ))
                .child(self.button(
                    "snoozed",
                    self.tr("含稍后提醒", "Show snoozed"),
                    state.show_snoozed,
                    |v, _| {
                        let a = &mut v.workbench.automation;
                        a.show_snoozed = !a.show_snoozed;
                        a.selected.clear()
                    },
                )),
        );
        let mut actions = self.row();
        for (key, days, label) in [
            ("next-day", 1, self.tr("明天提醒", "Tomorrow")),
            ("next-week", 7, self.tr("一周后", "Next week")),
            ("resolve", 0, self.tr("标记已处理", "Mark handled")),
        ] {
            actions = actions.child(self.button(key, label, false, move |v, c| {
                let today = project::today();
                let next = (days > 0).then(|| a::date_add(&today, days).ok()).flatten();
                let keys = std::mem::take(&mut v.workbench.automation.selected);
                let result = a::process_inbox(&mut v.snapshot, &keys, next.as_deref(), &today)
                    .map(|n| format!("已处理 / Updated {n}"));
                run(v, c, result)
            }));
        }
        root = root.child(actions).child(self.caption(self.tr(
            "处理提醒不会自动批准修改，也不会替客户确认。",
            "Handling a reminder never approves a change or acts for the customer.",
        )));
        if state.proposal.is_some() {
            root = root.child(self.row().child(self.button(
                "pending",
                self.tr("有项目提案待审", "Pending proposals"),
                true,
                |v, _| page(v, Page::Draft),
            )))
        }
        let mut count = 0;
        for (index, item) in rows
            .into_iter()
            .filter(|r| !r.snoozed || state.show_snoozed)
            .enumerate()
        {
            let (label, target) = match item.category {
                a::Category::Comment => (self.tr("客户批注", "Feedback"), "delivery"),
                a::Category::Broken => (self.tr("断链", "Broken link"), "knowledge"),
                a::Category::Due => (self.tr("到期", "Due"), "automation"),
                a::Category::Approval => (self.tr("审批", "Approval"), "automation"),
                a::Category::Review => (
                    self.tr("待复核", "Review"),
                    if self.v.snapshot.bases.iter().any(|b| b.doc_id == item.doc) {
                        "automation"
                    } else {
                        "references"
                    },
                ),
            };
            let id = item.doc;
            let selected = state.selected.contains(&item.key);
            let mark = if selected { "✓" } else { "+" };
            root = root.child(
                self.card()
                    .child(self.caption(&item.group))
                    .child(self.title(&item.title))
                    .child(
                        self.row()
                            .child(self.button(
                                &format!("inbox-pick-{index}"),
                                &format!("{mark}  {label}"),
                                selected,
                                move |v, _| {
                                    let keys = &mut v.workbench.automation.selected;
                                    if !keys.remove(&item.key) {
                                        keys.insert(item.key.clone());
                                    }
                                },
                            ))
                            .child(self.button(
                                &format!("inbox-open-{index}"),
                                self.tr("打开", "Open"),
                                false,
                                move |v, c| {
                                    if target == "automation" {
                                        v.close_project(c);
                                        v.open_doc(id, c)
                                    } else {
                                        v.go_project(target, c)
                                    }
                                },
                            )),
                    ),
            );
            count += 1;
        }
        if count == 0 {
            root =
                root.child(self.caption(self.tr("没有需要处理的提醒", "No reminders to process")))
        }
        root
    }
}
