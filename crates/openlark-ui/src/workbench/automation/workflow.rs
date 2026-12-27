use super::*;

fn prepare_schedule(v: &mut View, key: &str, day: &str) {
    match a::simulate(&v.snapshot, scope(v), key, day) {
        Ok(plan) => {
            v.workbench.automation.schedule = Some(plan);
            v.workbench.status.clear()
        }
        Err(e) => {
            v.workbench.automation.schedule = None;
            v.workbench.status = e
        }
    }
}

impl Ui<'_> {
    pub(super) fn tasks(&self) -> Div {
        let sc = self.scope;
        let s = &self.v.snapshot;
        let mut creation = self
            .card()
            .child(self.title(self.tr("把选中段落转成任务", "Create a task from a paragraph")))
            .child(self.input("owner", self.tr("负责人，可留空", "Owner (optional)")))
            .child(self.input(
                "due",
                self.tr(
                    "截止日期 YYYY-MM-DD，可留空",
                    "Due date YYYY-MM-DD (optional)",
                ),
            ));
        let mut pick = self.row().child(self.button(
            "board-new",
            self.tr("新建任务表", "New board"),
            self.state.board.is_none(),
            |v, _| v.workbench.automation.board = None,
        ));
        for b in s.bases.iter().filter(|b| sc.contains(s, b.doc_id)) {
            let id = b.doc_id;
            pick = pick.child(self.button(
                &format!("board-{id}"),
                &trim(&b.name, 16),
                self.state.board == Some(id),
                move |v, _| v.workbench.automation.board = Some(id),
            ));
        }
        creation = creation.child(pick);
        let mut found = false;
        for (i, src) in self
            .state
            .picked
            .iter()
            .enumerate()
            .filter(|(_, s)| matches!(s.anchor.location, a::Location::Line(_)))
        {
            if !src.current(s, sc) {
                continue;
            }
            found = true;
            let source = src.clone();
            creation = creation
                .child(self.caption(&trim(&src.text, 240)))
                .child(self.row().child(self.button(
                    &format!("make-{i}"),
                    self.tr("从此段创建", "Create from this line"),
                    true,
                    move |v, c| {
                        let args = a::Assignment {
                            owner: v.workbench.value("automation-owner").trim().into(),
                            due: v.workbench.value("automation-due").trim().into(),
                            board: v.workbench.automation.board,
                            ..Default::default()
                        };
                        let result =
                            a::task_from_note(&mut v.snapshot, sc, &source, args).map(|k| {
                                v.workbench.automation.board = a::parse_task(&k).map(|r| r.0);
                                for src in &mut v.workbench.automation.picked {
                                    if let Some(fresh) = a::source_at(&v.snapshot, sc, &src.anchor)
                                    {
                                        *src = fresh
                                    }
                                }
                                format!("已关联任务 / Linked task {k}")
                            });
                        run(v, c, result);
                    },
                )));
        }
        if !found {
            creation = creation.child(self.row().child(self.button(
                "to-notes",
                self.tr("选取纪要段落", "Select meeting notes"),
                false,
                |v, _| page(v, Page::Sources),
            )))
        }
        let mut root = self.column().child(creation);
        let Ok(l) = a::Ledger::read(s) else {
            return root;
        };
        let tasks = a::tasks(s, sc, &l);
        root = root.child(self.title(&format!(
            "{} · {}",
            self.tr("任务列表", "Tasks"),
            tasks.len()
        )));
        for task in tasks
            .into_iter()
            .filter(|t| self.state.board.is_none_or(|board| board == t.board))
            .take(120)
        {
            let row = &task.row;
            let mut card = self
                .card()
                .child(self.title(&row.title))
                .child(self.caption(&format!(
                    "{} · {} · {} · {}",
                    project::path(s, task.board),
                    row.status.label(),
                    row.owner,
                    row.due_date
                )));
            let r = task.clone();
            let mut buttons = self.row().child(self.button(
                &format!("done-{}", task.key),
                if row.done {
                    self.tr("重新打开", "Reopen")
                } else {
                    self.tr("完成", "Complete")
                },
                !row.done,
                move |v, c| {
                    let status =
                        a::set_done(&mut v.snapshot, sc, &r, !r.row.done, &project::today())
                            .map(|_| "已更新 / Updated".into());
                    run(v, c, status);
                },
            ));
            if let Some(anchor) = task.track.origin.clone() {
                buttons = buttons.child(self.button(
                    &format!("origin-{}", task.key),
                    self.tr("回到纪要", "Go to notes"),
                    false,
                    move |v, c| visit(v, c, &anchor),
                ));
            }
            let key = task.key.clone();
            buttons = buttons.child(self.button(
                &format!("plan-{key}"),
                self.tr("排期", "Schedule"),
                false,
                move |v, _| {
                    v.workbench.automation.milestone = Some(key.clone());
                    v.workbench.automation.schedule = None;
                    page(v, Page::Timeline)
                },
            ));
            card = card.child(buttons);
            root = root.child(card)
        }
        root
    }

    pub(super) fn timeline(&self) -> Div {
        let sc = self.scope;
        let s = &self.v.snapshot;
        let Ok(l) = a::Ledger::read(s) else {
            return self.caption("Invalid project data");
        };
        let tasks = a::tasks(s, sc, &l);
        let mut root = self.column().child(self.caption(self.tr(
            "选择里程碑，拖动日期或输入新日期。确认前不会改动任务。",
            "Pick a milestone, then drag or enter a date. Review before saving.",
        )));
        let mut choices = self.row();
        for t in tasks.iter().filter(|t| !t.row.done).take(100) {
            let key = t.key.clone();
            choices = choices.child(self.button(
                &format!("mile-{key}"),
                &trim(&t.row.title, 18),
                self.state.milestone.as_ref() == Some(&key),
                move |v, _| {
                    v.workbench.automation.milestone = Some(key.clone());
                    v.workbench.automation.schedule = None;
                    v.workbench.set("automation-day", "");
                },
            ));
        }
        root = root.child(choices);
        let Some(task) = tasks
            .iter()
            .find(|t| Some(&t.key) == self.state.milestone.as_ref() && !t.row.done)
        else {
            return root.child(self.row().child(self.button(
                "tasks",
                self.tr("管理任务", "Manage tasks"),
                false,
                |v, _| page(v, Page::Tasks),
            )));
        };
        let key = task.key.clone();
        let mut card = self
            .card()
            .child(self.title(&format!("{} · {}", task.row.title, task.row.due_date)))
            .child(self.drag(task))
            .child(self.input("day", self.tr("新日期 YYYY-MM-DD", "New date YYYY-MM-DD")))
            .child(self.row().child(self.button(
                "predict",
                self.tr("预览影响", "Preview changes"),
                true,
                move |v, _| {
                    let day = v.workbench.value("automation-day").trim().to_owned();
                    prepare_schedule(v, &key, &day)
                },
            )));
        if let Some(plan) = &self.state.schedule {
            for change in &plan.shifts {
                card = card.child(self.caption(&format!(
                    "{} · {} → {} · {}",
                    change.task.row.title,
                    change.task.row.due_date,
                    change.after,
                    change.explanation
                )));
            }
            for warning in &plan.warnings {
                card = card.child(self.lines(
                    &format!("{} · {warning}", self.tr("同日排期", "Same-day overlap")),
                    13.,
                    self.t.status_rev_fg,
                ))
            }
            card = card.child(self.row().child(self.button(
                "reschedule",
                self.tr("确认调整日期", "Confirm new dates"),
                true,
                |v, c| {
                    if let Some(plan) = v.workbench.automation.schedule.take() {
                        let result = plan
                            .apply(&mut v.snapshot)
                            .map(|_| "已调整 / Rescheduled".into());
                        run(v, c, result)
                    }
                },
            )));
        }
        let mut deps = self.row();
        for p in tasks.iter().filter(|p| p.key != task.key).take(100) {
            let target = task.key.clone();
            let prior = p.key.clone();
            deps = deps.child(self.button(
                &format!("dep-{prior}"),
                &trim(&p.row.title, 20),
                task.track.depends_on.contains(&prior),
                move |v, c| {
                    let result = a::dependency(&mut v.snapshot, sc, &target, &prior)
                        .map(|_| "依赖已更新 / Dependencies updated".into());
                    v.workbench.automation.schedule = None;
                    run(v, c, result)
                },
            ))
        }
        let mut reminders = self.row();
        for n in [0u32, 1, 3, 7] {
            let key = task.key.clone();
            reminders = reminders.child(self.button(
                &format!("reminder-{n}"),
                &format!("{n} d"),
                task.track.reminder == n,
                move |v, c| {
                    let result = a::reminder(&mut v.snapshot, sc, &key, n)
                        .map(|_| "提醒已更新 / Reminder updated".into());
                    run(v, c, result)
                },
            ));
        }
        root.child(
            card.child(self.title(self.tr("前置任务", "Prerequisites")))
                .child(deps)
                .child(self.title(self.tr("收件箱提前提醒天数", "Days of advance notice")))
                .child(reminders),
        )
    }

    fn drag(&self, task: &a::Task) -> Div {
        let base = if task.row.due_date.is_empty() {
            project::today()
        } else {
            task.row.due_date.clone()
        };
        let a = self.e.clone();
        let b = self.e.clone();
        let c = self.e.clone();
        let key = task.key.clone();
        h_flex()
            .id("automation-drag")
            .h(44.)
            .w_full()
            .rounded(8.)
            .items_center()
            .justify_center()
            .bg(self.t.active_bg)
            .cursor_pointer()
            .child(
                text(self.tr(
                    "←  拖动里程碑 · 每格一天  →",
                    "← Drag milestone · one day per step →",
                ))
                .size(13.)
                .color(self.t.kit.accent),
            )
            .on_mouse_down(move |ev, _, app| {
                a.update(app, |v, c| {
                    v.workbench.automation.drag = Some((ev.position.x, base.clone()));
                    c.notify();
                    true
                })
            })
            .on_mouse_move(move |ev, _, app| {
                b.update(app, |v, c| {
                    let Some((origin, day)) = &v.workbench.automation.drag else {
                        return false;
                    };
                    if let Ok(next) =
                        a::date_add(day, ((ev.position.x - origin) / 20.).round() as i64)
                    {
                        v.workbench.set("automation-day", next);
                        c.notify();
                    }
                    true
                })
            })
            .on_mouse_up(move |_, _, app| {
                c.update(app, |v, c| {
                    if v.workbench.automation.drag.take().is_none() {
                        return false;
                    }
                    let day = v.workbench.value("automation-day").to_owned();
                    prepare_schedule(v, &key, &day);
                    c.notify();
                    true
                })
            })
    }
}
