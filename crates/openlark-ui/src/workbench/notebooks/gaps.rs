use super::*;
use openlark_core::automation::{self, Scope};

impl Frame<'_> {
    pub(super) fn gaps(&self, answer: &Answer) -> Div {
        let mut people = row();
        let mut names = std::collections::BTreeSet::new();
        for (i, user) in std::iter::once(&self.v.snapshot.user.name)
            .chain(self.v.snapshot.org_members.iter().map(|m| &m.name))
            .filter(|n| !n.is_empty() && names.insert((*n).clone()))
            .take(8)
            .enumerate()
        {
            let selected = user.clone();
            people = people.child(self.button(
                &format!("nb-person-{i}"),
                &short(user, 16),
                self.v.workbench.value("nb-owner") == user.as_str(),
                move |v, _| {
                    v.workbench.set("nb-owner", selected.clone());
                },
            ));
        }
        let owner = self.l("负责人", "Assignee");
        self.panel()
            .id("nb-gap")
            .gap(12.)
            .child(
                row()
                    .child(surface::glyph(surface::WARNING, self.t.status_rev_fg))
                    .child(self.label(self.l("缺少可核验的依据", "Insufficient evidence"))),
            )
            .child(self.note(&format!(
                    "{} {} · {}",
                    self.l("已知片段", "Known passages"),
                    answer
                        .hits
                        .iter()
                        .filter(|h| !h.stale && h.reason != "context")
                        .count(),
                    self.l(
                        "请补充原始资料或调整来源。",
                        "Add primary sources or adjust the selection."
                    )
                )))
            .child(self.note(&format!(
                "{} · {}",
                self.l("未知", "Unanswered"),
                answer.unknown.join(" · ")
            )))
            .child(surface::rule(self.t))
            .child(
                row()
                    .child(surface::glyph(surface::PERSON, self.t.kit.text_secondary))
                    .child(self.label(self.l("请成员补充资料", "Assign a follow-up"))),
            )
            .child(people)
            .child(self.input("nb-owner", owner))
            .child(self.input(
                "nb-due",
                self.l(
                    "截止日期 YYYY-MM-DD，可留空",
                    "Due date YYYY-MM-DD (optional)",
                ),
            ))
            .child(self.note(self.l(
                "创建关联任务和来源笔记，不会自动分享资料或发送邮件。",
                "Create a linked task and source note. No files or email are sent.",
            )))
            .child(row().child(self.button(
                "nb-gap-assign",
                self.l("生成补充资料待办", "Create follow-up task"),
                true,
                |v, c| {
                    let Some(answer) = v.workbench.notebooks.answer.as_ref() else {
                        return;
                    };
                    match nb::assign(
                        &mut v.snapshot,
                        v.active_workspace_id,
                        &v.workbench.notebook,
                        answer,
                        v.workbench.value("nb-owner"),
                        v.workbench.value("nb-due"),
                    ) {
                        Ok(gap) => {
                            v.project_changed(c);
                            change_tab(v, Tab::Saved);
                            v.workbench.status = format!(
                                "{} · {}",
                                tr(v, "已关联项目任务", "Project task linked"),
                                gap.task
                            );
                        }
                        Err(err) => v.workbench.status = err,
                    }
                },
            )))
    }

    pub(super) fn tracking(&self, lib: &Library) -> (Div, usize) {
        let mut out = col();
        let mut count = 0;
        for gap in lib.gaps.iter().rev().filter(|g| g.notebook == self.key()) {
            let Some(task) = gap.current(&self.v.snapshot, self.workspace()) else {
                continue;
            };
            let doc = gap.doc;
            let done = task.row.done;
            let key = task.key.clone();
            let board = task.board;
            let row_id = task.row.id;
            let label = format!(
                "{} · {} · {}",
                task.row.owner,
                task.row.due_date,
                task.row.status.label()
            );
            count += 1;
            out = out.child(
                self.panel()
                    .id(format!("nb-task-{doc}"))
                    .child(
                        row()
                            .child(crate::icons::todo_box(
                                done,
                                17.,
                                self.t.kit.accent,
                                self.t.kit.border,
                            ))
                            .child(self.label(&task.row.title)),
                    )
                    .child(self.note(&label))
                    .child(
                        row()
                            .child(self.button(
                                &format!("nb-origin-{doc}"),
                                self.l("来源笔记", "Source note"),
                                false,
                                move |v, c| {
                                    v.close_project(c);
                                    v.visit_evidence(doc, "line:0", c)
                                },
                            ))
                            .child(self.button(
                                &format!("nb-board-{doc}"),
                                self.l("任务表", "Task board"),
                                false,
                                move |v, c| {
                                    v.close_project(c);
                                    v.open_doc(board, c);
                                    v.base_extras.inspected_record_id = Some(row_id)
                                },
                            ))
                            .child(div().flex_1())
                            .child(self.link(
                                &format!("nb-task-toggle-{doc}"),
                                if done {
                                    self.l("重新打开", "Reopen")
                                } else {
                                    self.l("标记完成", "Mark done")
                                },
                                true,
                                move |v, c| {
                                    let scope = Scope::root(v.active_workspace_id);
                                    if let Err(err) = automation::set_done(
                                        &mut v.snapshot,
                                        scope,
                                        &task,
                                        !done,
                                        &openlark_core::project::today(),
                                    ) {
                                        v.workbench.status = err
                                    } else {
                                        v.project_changed(c);
                                        v.workbench.status = format!(
                                            "{} · {}",
                                            tr(v, "已同步任务状态", "Task status updated"),
                                            key
                                        )
                                    }
                                },
                            )),
                    ),
            );
        }
        (out, count)
    }
}
