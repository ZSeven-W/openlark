use super::*;

pub(super) fn prepare(v: &mut View) {
    let sc = scope(v);
    let selected = v.workbench.automation.picked.clone();
    let instruction = v.workbench.value("automation-command").to_owned();
    match a::Proposal::prepare(
        &v.snapshot,
        sc,
        selected,
        &instruction,
        v.admin_extras.locale != Locale::ZhCn,
    ) {
        Ok(p) => {
            clear_preview(v);
            v.workbench.automation.proposal = Some(p);
            page(v, Page::Draft)
        }
        Err(err) => v.workbench.status = err,
    }
}

fn refresh(v: &mut View) {
    let sc = scope(v);
    let before = &v.workbench.automation.picked;
    let refreshed = before
        .iter()
        .map(|s| a::source_at(&v.snapshot, sc, &s.anchor))
        .collect::<Option<Vec<_>>>();
    let Some(current) = refreshed else {
        v.workbench.status = "材料已删除或无权访问，请重新选取 / Source unavailable".into();
        return;
    };
    clear_preview(v);
    v.workbench.automation.picked = current;
    page(v, Page::Sources);
    v.workbench.status = "已重新读取，请复核所选片段 / Verify the refreshed excerpts".into();
}

impl Ui<'_> {
    pub(super) fn sources(&self) -> Div {
        let s = &self.v.snapshot;
        let sc = self.scope;
        let selected = self.state.picked.len();
        let mut selection = self
            .card()
            .border_color(self.t.callout_border)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(9.)
                    .child(crate::icons::list_view(18., self.t.kit.accent))
                    .child(div().flex_1().min_w(0.).child(
                        self.title(self.tr("只使用勾选的材料", "Choose supporting material")),
                    )),
            )
            .child(self.caption(self.tr(
                "先选文件，再点段落或单元格。生成的草稿需确认才会保存。默认只用本地检索。",
                "Choose files, then lines or cells. Local by default. Review before saving.",
            )))
            .child(self.input(
                "docs",
                self.tr("按路径找文档、表格、看板或演示稿", "Filter files by path"),
            ));
        if self.v.active_module == openlark_core::NavModule::Doc
            && sc.contains(s, self.v.active_doc_id)
        {
            let active = self
                .v
                .active_block_id
                .and_then(|id| self.v.doc_blocks.iter().find(|b| b.id == id))
                .map(|d| d.text.trim())
                .filter(|t| !t.is_empty());
            if let Some(value) = active {
                let current = a::sources(s, sc, self.v.active_doc_id, value, 0, 2);
                if let [src] = current.as_slice() {
                    let source = src.clone();
                    let line = trim(&source.text, 100);
                    selection =
                        selection
                            .child(self.caption(&line))
                            .child(self.row().child(self.button(
                                "current",
                                self.tr("当前段落转任务", "Task from current paragraph"),
                                false,
                                move |v, _| {
                                    clear_preview(v);
                                    v.workbench.automation.picked = vec![source.clone()];
                                    page(v, Page::Tasks);
                                },
                            )));
                }
            }
        }
        let mut docs = self.row();
        let query = self
            .v
            .workbench
            .value("automation-docs")
            .trim()
            .to_lowercase();
        let mut seen = 0;
        for d in s.docs.iter().filter(|d| {
            matches!(d.kind.as_str(), "sheet" | "slides" | "base" | "doc") && sc.contains(s, d.id)
        }) {
            let id = d.id;
            let label = project::path(s, id);
            if !label.to_lowercase().contains(&query) {
                continue;
            }
            if seen < 16 {
                let selected = self.state.doc == Some(id);
                docs = docs.child(
                    h_flex()
                        .items_center()
                        .gap(3.)
                        .pl(6.)
                        .pr(2.)
                        .rounded(8.)
                        .bg(if selected {
                            self.t.active_bg
                        } else {
                            self.t.surface_subtle
                        })
                        .child(crate::icons::file_kind(&d.kind, 16.))
                        .child(self.button(
                            &format!("doc-{id}"),
                            &trim(&label, ((self.width - 116.) / 14.).clamp(5., 20.) as usize),
                            selected,
                            move |v, _| {
                                v.workbench.automation.doc = Some(id);
                                v.workbench.automation.offset = 0;
                                v.workbench.set("automation-filter", "");
                            },
                        )),
                );
            }
            seen += 1;
        }
        if seen == 0 {
            selection = selection
                .child(self.caption(self.tr(
                    "未找到文档。先创建或导入文件。",
                    "No matching documents. Create or import a file.",
                )))
                .child(self.row().child(self.button(
                    "import",
                    self.tr("导入资料", "Import"),
                    false,
                    |v, c| v.go_project("formats", c),
                )));
        } else {
            selection = selection.child(docs);
            if seen > 16 {
                selection = selection.child(self.caption(self.tr(
                    "已显示前 16 项，请用路径缩小范围。",
                    "Showing the first 16 files. Refine by path.",
                )))
            }
        }
        if let Some(id) = self.state.doc.filter(|id| sc.contains(s, *id)) {
            let filter = self.v.workbench.value("automation-filter");
            let page_size = 7;
            let offset = self.state.offset;
            let excerpts = a::sources(s, sc, id, filter, offset, page_size + 1);
            selection = selection
                .child(self.title(&project::path(s, id)))
                .child(self.input(
                    "filter",
                    self.tr("检索片段或单元格地址", "Find an excerpt or cell"),
                ));
            let mut actions = self.row().child(self.button(
                "first",
                self.tr("返回首项", "First"),
                false,
                |v, _| v.workbench.automation.offset = 0,
            ));
            if offset > 0 {
                actions = actions.child(self.button(
                    "previous",
                    self.tr("上一页", "Previous"),
                    false,
                    move |v, _| v.workbench.automation.offset = offset.saturating_sub(page_size),
                ));
            }
            if excerpts.len() > page_size {
                actions = actions.child(self.button(
                    "next",
                    self.tr("下一页", "Next"),
                    false,
                    move |v, _| v.workbench.automation.offset = offset + page_size,
                ));
            }
            selection = selection.child(actions);
            if excerpts.is_empty() {
                selection = selection.child(self.caption(self.tr(
                    "没有匹配片段，可返回首项再检索。",
                    "No excerpts here. Return to the first page.",
                )))
            }
            for (i, excerpt) in excerpts.into_iter().take(page_size).enumerate() {
                let on = self.state.picked.iter().any(|a| a.anchor == excerpt.anchor);
                let mark = if on { "✓" } else { "+" };
                let label = format!("{mark}  {}", excerpt.anchor.label());
                let displayed = trim(&format!("{} {}", excerpt.heading, excerpt.text), 125);
                selection = selection.child(
                    self.row()
                        .child(
                            self.button(&format!("excerpt-{i}"), &label, on, move |v, _| {
                                clear_preview(v);
                                let p = &mut v.workbench.automation.picked;
                                if let Some(i) = p.iter().position(|s| s.anchor == excerpt.anchor) {
                                    p.remove(i);
                                } else if p.len() < 32 {
                                    p.push(excerpt.clone());
                                } else {
                                    v.workbench.status =
                                        "最多选择 32 段 / Select up to 32 excerpts".into()
                                }
                            }),
                        )
                        .child(div().flex_1().min_w(0.).child(self.lines(
                            &displayed,
                            12.,
                            self.t.kit.text_primary,
                        ))),
                );
            }
        }
        let mut list = self.card().child(
            h_flex()
                .w_full()
                .items_center()
                .gap(9.)
                .child(crate::icons::sparkles(18., self.t.memory_accent))
                .child(
                    text(self.tr("已选材料", "Selection"))
                        .size(15.)
                        .weight(650)
                        .color(self.t.kit.text_primary),
                )
                .child(
                    h_flex()
                        .px(8.)
                        .h(23.)
                        .rounded(6.)
                        .bg(self.t.memory_soft)
                        .items_center()
                        .child(controls::caption(
                            &format!("{selected} / 32"),
                            12.,
                            600,
                            self.t.memory_accent,
                        )),
                ),
        );
        for (index, x) in self.state.picked.iter().enumerate() {
            let anchor = x.anchor.clone();
            let allowed = sc.contains(s, anchor.doc);
            let label = if allowed {
                trim(&x.cite(), 24)
            } else {
                self.tr("来源不可用", "Unavailable").to_string()
            };
            list = list.child(
                self.row()
                    .child(
                        self.button(&format!("goto-{index}"), &label, false, move |v, c| {
                            visit(v, c, &anchor)
                        }),
                    )
                    .child(self.button(
                        &format!("remove-{index}"),
                        self.tr("移除", "Remove"),
                        false,
                        move |v, _| {
                            clear_preview(v);
                            if index < v.workbench.automation.picked.len() {
                                v.workbench.automation.picked.remove(index);
                            }
                        },
                    )),
            );
            if allowed {
                list = list.child(self.caption(&trim(&x.text, 220)))
            }
        }
        list = list
            .when(selected > 0, |d| {
                d.child(div().w_full().h(1.).bg(self.t.border_subtle))
            })
            .child(self.input(
                "command",
                self.tr(
                    "例如 把参会人数改为 1200，或生成项目简报",
                    "Example: change headcount to 1200 or draft a brief",
                ),
            ))
            .child(
                self.row()
                    .child(self.button(
                        "draft",
                        self.tr("生成四份草稿", "Prepare four drafts"),
                        true,
                        |v, _| prepare(v),
                    ))
                    .child(self.button(
                        "task-turn",
                        self.tr("转为任务", "Make task"),
                        false,
                        |v, _| page(v, Page::Tasks),
                    ))
                    .child(self.button(
                        "model",
                        self.tr("模型与资料范围", "Model & excerpts"),
                        false,
                        |v, _| page(v, Page::Model),
                    ))
                    .child(self.button(
                        "refresh",
                        self.tr("重新读取", "Refresh"),
                        false,
                        |v, _| refresh(v),
                    )),
            );
        self.column().child(selection).child(list)
    }

    fn receipt(&self) -> Div {
        let mut root = self.column();
        let Some(receipt) = self
            .state
            .receipt
            .as_ref()
            .filter(|r| r.scope == self.scope)
        else {
            return root;
        };
        let mut links = self.row();
        for &id in &receipt.created {
            if !self.scope.contains(&self.v.snapshot, id) {
                continue;
            }
            links = links.child(self.button(
                &format!("open-{id}"),
                &trim(&project::path(&self.v.snapshot, id), 22),
                false,
                move |v, c| {
                    if scope(v).contains(&v.snapshot, id) {
                        v.close_project(c);
                        v.open_doc(id, c)
                    }
                },
            ));
        }
        root = root.child(
            self.card()
                .child(self.title(self.tr("本次生成的材料", "Applied changes")))
                .child(links)
                .child(self.button(
                    "undo",
                    self.tr("撤销上次提交，保留后续修改", "Undo, keeping later edits"),
                    false,
                    |v, c| {
                        if let Some(r) = v.workbench.automation.receipt.take() {
                            let result = r
                                .undo(&mut v.snapshot)
                                .map(|(n, k)| format!("撤销 / Undone {n} · 保留 / Kept {k}"));
                            if result.is_err() {
                                v.workbench.automation.receipt = Some(r);
                            }
                            run(v, c, result);
                        }
                    },
                )),
        );
        root
    }

    pub(super) fn draft(&self) -> Div {
        let mut root = self.receipt();
        let Some(p) = self.state.proposal.as_ref() else {
            return root
                .child(self.caption(self.tr(
                    "从材料页选择片段。内容会先显示预览，未经确认不会写入项目。",
                    "Choose excerpts in Sources. Changes stay in preview until approved.",
                )))
                .child(self.row().child(self.button(
                    "to-sources",
                    self.tr("选取材料", "Choose sources"),
                    true,
                    |v, _| page(v, Page::Sources),
                )));
        };
        if !valid_proposal(self.v, p) {
            return root
                .child(self.caption(self.tr(
                    "材料已变更。请重新选择片段并生成新提案。",
                    "Evidence changed. Recheck sources and regenerate.",
                )))
                .child(
                    self.button("fresh", self.tr("刷新材料", "Refresh"), true, |v, _| {
                        refresh(v)
                    }),
                );
        }
        root = root.child(self.caption(&format!(
            "{} · {}",
            self.tr("请求", "Request"),
            p.instruction
        )));
        for (group, (field, options)) in p.conflicts.iter().enumerate() {
            let mut card = self.card().child(self.title(&format!(
                "{} · {field}",
                self.tr("数值不一致，选择权威来源", "Conflict · choose source")
            )));
            for (index, f) in options.iter().enumerate() {
                let active = p.authority.get(field) == Some(f);
                let label = format!("{} · {}", f.text, trim(&p.sources[f.index].cite(), 24));
                let f = f.clone();
                card = card.child(self.row().child(self.button(
                    &format!("preferred-{group}-{index}"),
                    &label,
                    active,
                    move |v, _| {
                        if let Some(draft) = &mut v.workbench.automation.proposal {
                            if let Err(e) = draft.choose(&f) {
                                v.workbench.status = e
                            }
                        }
                        v.workbench.automation.consent = None;
                        v.workbench.automation.sending = None;
                    },
                )));
            }
            root = root.child(card)
        }
        for (i, edit) in p.edits.iter().enumerate() {
            let source = &p.sources[edit.source];
            let label = if edit.accepted {
                self.tr("✓ 采纳", "✓ Include")
            } else {
                self.tr("跳过", "Skip")
            };
            root = root.child(
                self.card()
                    .child(self.title(&source.cite()))
                    .child(self.caption(&format!("− {}", source.text)))
                    .child(self.lines(&format!("+ {}", edit.after), 13., self.t.kit.accent))
                    .child(self.row().child(self.button(
                        &format!("edit-{i}"),
                        label,
                        edit.accepted,
                        move |v, _| {
                            if let Some(p) = &mut v.workbench.automation.proposal {
                                p.toggle_edit(i)
                            }
                            v.workbench.automation.consent = None;
                            v.workbench.automation.sending = None;
                        },
                    ))),
            );
        }
        if p.edits.iter().any(|e| {
            e.accepted
                && matches!(
                    p.sources[e.source].anchor.location,
                    a::Location::Cell { .. }
                )
        }) {
            match a::formula_preview(&self.v.snapshot, p) {
                Ok(effects) => {
                    for line in effects {
                        root = root.child(self.lines(&line, 12., self.t.status_done_fg))
                    }
                }
                Err(e) => root = root.child(self.caption(&e)),
            }
        }
        let pending = p.cards.iter().filter(|i| i.accepted).count();
        root = root
            .child(self.title(&format!(
                "{}  ·  {}/{}",
                self.tr("确认要写入的建议", "Choose outputs"),
                pending,
                p.cards.len()
            )))
            .child(
                self.row()
                    .child(self.button(
                        "none",
                        self.tr("跳过全部生成稿", "Skip all drafts"),
                        false,
                        |v, _| {
                            if let Some(p) = &mut v.workbench.automation.proposal {
                                for r in &mut p.cards {
                                    r.accepted = false
                                }
                            }
                        },
                    ))
                    .child(self.button(
                        "ask",
                        self.tr("交给指定模型起草", "Use selected model"),
                        false,
                        |v, _| page(v, Page::Model),
                    ))
                    .child(self.button(
                        "apply-top",
                        self.tr("提交已选变更", "Apply selection"),
                        true,
                        apply,
                    )),
            );
        for (i, r) in p.cards.iter().enumerate() {
            let src = &p.sources[r.source];
            let label = match r.kind {
                a::Kind::Brief => self.tr("项目简报", "Brief"),
                a::Kind::Slide => self.tr("汇报稿", "Slides"),
                a::Kind::Task => self.tr("任务", "Task"),
                a::Kind::Risk => self.tr("风险", "Risk"),
            };
            let badge = if r.generated {
                "AI"
            } else {
                self.tr("本地", "Local")
            };
            let anchor = src.anchor.clone();
            let mut card = self
                .card()
                .child(
                    self.row()
                        .child(self.button(
                            &format!("item-{i}"),
                            &format!("{}  {badge} · {label}", if r.accepted { "✓" } else { "+" }),
                            r.accepted,
                            move |v, _| {
                                if let Some(p) = &mut v.workbench.automation.proposal {
                                    p.accept_item(i, !p.cards[i].accepted)
                                }
                            },
                        ))
                        .child(self.button(
                            &format!("cite-{i}"),
                            &trim(&src.cite(), 22),
                            false,
                            move |v, c| visit(v, c, &anchor),
                        )),
                )
                .child(self.title(&r.text));
            if r.kind == a::Kind::Task {
                card = card.child(self.caption(&format!(
                    "{} · {}",
                    if r.owner.is_empty() {
                        self.tr("未认领", "Unassigned")
                    } else {
                        &r.owner
                    },
                    if r.due.is_empty() {
                        self.tr("未排期", "No date")
                    } else {
                        &r.due
                    }
                )))
            }
            root = root.child(card);
        }
        root.child(
            self.row()
                .child(self.button(
                    "apply-bottom",
                    self.tr("提交已选变更", "Apply selection"),
                    true,
                    apply,
                ))
                .child(self.button(
                    "discard",
                    self.tr("放弃提案", "Discard"),
                    false,
                    |v, _| clear_preview(v),
                )),
        )
    }
}

pub(super) fn valid_proposal(v: &View, p: &a::Proposal) -> bool {
    scope(v) == p.scope
        && p.verify(&v.snapshot).is_ok()
        && v.workbench
            .value("automation-command")
            .chars()
            .take(1000)
            .eq(p.instruction.chars())
}

fn apply(v: &mut View, c: &mut Context<View>) {
    let Some(p) = &v.workbench.automation.proposal else {
        return;
    };
    if !valid_proposal(v, p) {
        v.workbench.status = "资料或指令已变化，请重新生成 / Refresh required".into();
        return;
    }
    match p.apply(&mut v.snapshot) {
        Ok(r) => {
            clear_preview(v);
            v.workbench.automation.picked.clear();
            v.workbench.automation.receipt = Some(r);
            v.workbench.status = "提交成功 / Applied".into();
            v.workbench.scroll = 0.;
            v.project_changed(c);
        }
        Err(e) => v.workbench.status = e,
    }
}
