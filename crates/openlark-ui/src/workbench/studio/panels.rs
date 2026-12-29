use super::{
    widgets::{col, row, Ui},
    *,
};
use crate::icons;

impl Ui<'_> {
    pub fn panes(&self) -> Div {
        let wide = self.w >= 870.;
        let gap = 16.;
        let usable = self.w - 2. * gap;
        let left = if wide {
            (usable * 0.24).max(214.)
        } else {
            self.w
        };
        let right = if wide {
            (usable * 0.35).max(272.)
        } else {
            self.w
        };
        let center = if wide { usable - left - right } else { self.w };
        let v = self.v;
        let count = selected(v).len();
        let tools = row()
            .gap(10.)
            .child(icons::wiki(17., self.t.kit.text_secondary))
            .child(controls::caption(
                &short(&book_label(v), if wide { 24 } else { 10 }),
                14.,
                600,
                self.t.kit.text_primary,
            ))
            .child(self.badge(
                &format!("{count} {}", self.label("条依据", "selected")),
                false,
            ))
            .child(div().flex_1())
            .child(self.choice(
                "notebooks",
                self.label("管理来源", "Sources"),
                false,
                |v, c| v.go_project("notebooks", c),
            ))
            .child(div().w(1.).h(15.).bg(self.t.kit.border))
            .child(icons::clock(15., self.t.kit.accent))
            .child(self.choice(
                "history",
                self.label("已保存成果", "Saved work"),
                true,
                |v, _| {
                    v.workbench.studio.history = true;
                    v.workbench.studio.preview_page = 0;
                    v.workbench.scroll = 0.;
                },
            ));
        let items = if wide {
            h_flex().items_start().w_full()
        } else {
            col()
        };
        col().id("studio-root").gap(16.).child(tools).child(
            items
                .gap(gap)
                .child(self.sources(left - 36.).w(left).flex_shrink_0())
                .child(self.chat(center - 36.).w(center).flex_shrink_0())
                .child(self.outcomes(right - 36.).w(right).flex_shrink_0()),
        )
    }

    fn sources(&self, w: f32) -> Div {
        let mut panel = self
            .card()
            .id("studio-sources")
            .child(self.heading(1, self.label("来源", "Sources")));
        let st = self.st;
        let all = &self.v.workbench.evidence;
        if all.is_empty() {
            return panel.child(self.inset()
                .child(self.title(self.label("从原文开始","Start from sources"),w-22.))
                .child(self.subtle(self.label("在对话区搜索当前笔记本，或先选择工作区文档、网页、PDF 和字幕。","Search the current notebook or select documents, websites, PDFs and captions."),w-22.)))
                .child(row().child(self.button("choose",self.label("选择资料","Choose sources"),false,|v,c|v.go_project("notebooks",c)))
                .child(self.choice("path",self.label("代码路径","Code graph"),false,|v,c|v.go_project("codegraph",c))));
        }
        panel = panel.child(self.subtle(
            self.label("选择本次研究使用的段落", "Choose passages for this draft"),
            w,
        ));
        let page = st.source_page.min((all.len() - 1) / PAGE);
        for (i, e) in all.iter().enumerate().skip(page * PAGE).take(PAGE) {
            if !valid(self.v, e) {
                panel = panel.child(self.badge(
                    &format!("[{}] {}", i + 1, self.label("需复核", "Recheck")),
                    true,
                ));
                continue;
            }
            let include = !st.omitted.contains(&e.id);
            let key = e.id.clone();
            let jump_to = e.clone();
            let scope = match e.audience.as_str() {
                "external" => self.label("可外发", "External"),
                "team" => self.label("团队", "Team"),
                _ => self.label("个人", "Private"),
            };
            let label = format!("[{}]  {scope}", i + 1);
            let display = studio::location(e);
            panel = panel.child(
                col()
                    .gap(6.)
                    .pt(5.)
                    .child(
                        row()
                            .gap(4.)
                            .child(
                                self.choice(
                                    &format!("toggle-{i}"),
                                    &label,
                                    include,
                                    move |v, _| {
                                        let st = &mut v.workbench.studio;
                                        if !st.omitted.remove(&key) {
                                            st.omitted.insert(key.clone());
                                        }
                                        st.approved = None;
                                    },
                                )
                                .gap(6.)
                                .child(icons::todo_box(
                                    include,
                                    16.,
                                    self.t.kit.accent,
                                    self.t.kit.border_strong,
                                )),
                            )
                            .child(div().flex_1())
                            .child(self.choice(
                                &format!("source-{i}"),
                                self.label("定位", "Open"),
                                true,
                                move |v, c| jump(v, &jump_to, c),
                            )),
                    )
                    .child(self.title(&short(&e.title, 40), w))
                    .child(self.subtle(
                        &format!("{} · {}", short(&display, 26), short(&e.revision, 10)),
                        w,
                    ))
                    .when(!(i + 1).is_multiple_of(PAGE) && i + 1 < all.len(), |d| {
                        d.child(self.line())
                    }),
            );
        }
        if all.len() > PAGE {
            panel = panel.child(self.pages("src", all.len(), page, PAGE));
        }
        panel
    }

    fn chat(&self, w: f32) -> Div {
        let v = self.v;
        let mut panel = self
            .card()
            .id("studio-chat")
            .child(self.heading(2, self.label("研究对话", "Research")))
            .child(
                col()
                    .gap(7.)
                    .rounded(10.)
                    .p(9.)
                    .border_1()
                    .border_color(self.t.callout_border)
                    .child(
                        controls::input(
                            QUERY,
                            self.label("提问或搜索关键词", "Question or keywords"),
                            self.t,
                            self.e.clone(),
                            self.win,
                            v,
                        )
                        .border_color(self.t.surface_card),
                    )
                    .child(self.line())
                    .child(
                        row()
                            .gap(6.)
                            .child(icons::lock(true, 14., self.t.kit.text_secondary))
                            .child(controls::caption(
                                self.label("本机检索", "Local"),
                                12.,
                                500,
                                self.t.kit.text_secondary,
                            ))
                            .child(div().flex_1())
                            .when(!selected(v).is_empty(), |d| {
                                d.child(self.choice(
                                    "follow",
                                    self.label("追问已选", "Follow up"),
                                    false,
                                    |v, _| ask(v, true),
                                ))
                            })
                            .child(self.button(
                                "ask",
                                self.label("查找依据", "Search"),
                                true,
                                |v, _| ask(v, false),
                            )),
                    ),
            );
        if v.workbench.evidence.is_empty() {
            let hint = if self.st.conversation.is_empty() {
                self.label(
                    "输入项目名称、决策或风险关键词，检索结果会附原始位置。",
                    "Search for a project, decision or risk to see cited excerpts.",
                )
            } else {
                self.label(
                    "没有找到可核验的依据。可换个问题或补充来源。",
                    "No verified passages. Refine your question or add sources.",
                )
            };
            panel = panel.child(self.inset().child(self.body(hint, w - 22.)));
        } else {
            let at = self
                .st
                .source_page
                .min((v.workbench.evidence.len() - 1) / PAGE);
            for (i, e) in v
                .workbench
                .evidence
                .iter()
                .enumerate()
                .skip(at * PAGE)
                .take(PAGE)
            {
                if !valid(v, e) || self.st.omitted.contains(&e.id) {
                    continue;
                }
                let hit = e.clone();
                panel = panel.child(
                    col()
                        .gap(6.)
                        .child(
                            row()
                                .child(
                                    self.choice(
                                        &format!("cite-{i}"),
                                        &format!("[{}] {}", i + 1, self.label("原文", "Source")),
                                        true,
                                        move |v, c| jump(v, &hit, c),
                                    )
                                    .bg(self.t.active_bg),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(0.)
                                        .child(self.subtle(&short(&e.title, 28), w - 108.)),
                                ),
                        )
                        .child(self.body(&short(&e.snippet, 178), w))
                        .when(i + 1 < v.workbench.evidence.len(), |d| d.child(self.line())),
                );
            }
        }
        if !self.st.conversation.is_empty() {
            panel = panel.child(self.title(self.label("最近的问题", "Recent questions"), w));
            for (index, (q, refs)) in self.st.conversation.iter().enumerate() {
                if refs.iter().any(|e| !valid(v, e)) {
                    continue;
                }
                let query = q.clone();
                let refs = refs.clone();
                panel = panel.child(
                    row()
                        .child(self.choice(
                            &format!("turn-{index}"),
                            &format!("{:02}", index + 1),
                            false,
                            move |v, _| {
                                if refs.iter().any(|e| !valid(v, e)) {
                                    expired(v);
                                    return;
                                }
                                v.workbench.set(QUERY, query.clone());
                                v.workbench.evidence.clone_from(&refs);
                                v.workbench.studio.omitted.clear();
                                v.workbench.studio.source_page = 0;
                                v.workbench.studio.approved = None;
                            },
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w(0.)
                                .child(self.subtle(&short(q, 58), w - 52.)),
                        ),
                );
            }
        }
        panel
    }

    fn outcomes(&self, w: f32) -> Div {
        let st = self.st;
        let v = self.v;
        let en = english(v);
        let mut kinds = row().gap(4.);
        for (i, kind) in Kind::ALL.into_iter().enumerate() {
            kinds = kinds.child(self.choice(
                &format!("kind-{i}"),
                kind.label(en),
                st.kind == kind,
                move |v, _| {
                    v.workbench.studio.kind = kind;
                    v.workbench.studio.pending_discard = false;
                },
            ));
        }
        let mut audience = row().gap(4.);
        for (i, a) in Audience::ALL.into_iter().enumerate() {
            audience = audience.child(self.choice(
                &format!("audience-{i}"),
                a.label(en),
                st.audience == a,
                move |v, _| {
                    v.workbench.studio.audience = a;
                    v.workbench.studio.pending_discard = false;
                },
            ));
        }
        let mut panel = self
            .card()
            .id("studio-results")
            .child(self.heading(3, self.label("研究成果", "Outputs")))
            .child(kinds)
            .child(col().gap(0.).child(audience).child(self.line()))
            .child(self.subtle(
                match st.audience {
                    Audience::Research => self.label(
                        "个人使用，可保留代码与测试。",
                        "For personal use, including code and tests.",
                    ),
                    Audience::Product => self.label(
                        "优先呈现决策与风险，仅含团队和外部文字。",
                        "Decisions and risks first. Team and external text only.",
                    ),
                    Audience::Client => self.label(
                        "仅使用外部评审笔记本中的可见文字。",
                        "Visible text from external-review notebooks only.",
                    ),
                },
                w,
            ));
        if st.pending_discard {
            panel = panel
                .child(self.badge(self.label("将替换手改内容", "Replaces edits"), true))
                .child(
                    row()
                        .child(self.button(
                            "replace",
                            self.label("替换", "Replace"),
                            true,
                            |v, _| make(v),
                        ))
                        .child(self.choice(
                            "keep",
                            self.label("保留", "Keep edits"),
                            false,
                            |v, _| {
                                let st = &mut v.workbench.studio;
                                st.pending_discard = false;
                                if let Some(d) = st.draft.as_ref() {
                                    st.audience = d.audience;
                                    st.kind = d.kind;
                                }
                            },
                        )),
                );
        } else {
            panel = panel.child(row().child(self.button(
                "make",
                self.label("整理成果", "Generate"),
                true,
                |v, _| make(v),
            )));
        }
        let Some(d) = st.draft.as_ref() else {
            return panel.child(self.inset().child(self.subtle(
                self.label(
                    "勾选依据后整理为草稿。可逐段编辑、更新或另存为原生文件。",
                    "Select evidence to make a draft. Edit each passage or save a new native copy.",
                ),
                w - 22.,
            )));
        };
        if d.audience != st.audience || d.kind != st.kind {
            return panel.child(self.subtle(
                self.label(
                    "重新整理以应用新的受众或类型。",
                    "Regenerate to apply changes.",
                ),
                w,
            ));
        }
        let outdated = d.parts.iter().filter(|p| !valid(v, &p.source)).count();
        let selected = draft_selected(v, d);
        if !selected && outdated == 0 {
            panel = panel.child(self.subtle(
                self.label(
                    "选材已变，请重新整理或恢复原选择。",
                    "Source selection changed. Regenerate or restore the selection.",
                ),
                w,
            ));
        }
        panel = panel
            .child(div().w_full().h(1.).bg(self.t.border_subtle))
            .child(
                row()
                    .child(self.badge(&format!("{} · {}", d.kind.label(en), d.parts.len()), false))
                    .when(outdated > 0, |d| {
                        d.child(self.badge(
                            &format!("{} {outdated}", self.label("有变化", "Changed")),
                            true,
                        ))
                    })
                    .when(selected && outdated == 0 && st.editing.is_none(), |d| {
                        d.child(self.choice(
                            "review",
                            self.label("检查与导出", "Review & export"),
                            true,
                            |v, _| approve(v),
                        ))
                    }),
            );
        if d.omitted.count() > 0 {
            panel = panel.child(self.subtle(
                &format!(
                    "{} {} · {} {}",
                    d.omitted.count(),
                    self.label("项未包含", "excluded"),
                    d.omitted.opaque,
                    self.label("项非可见文字", "non-displayable")
                ),
                w,
            ));
        }
        if d.kind == Kind::Timeline && outdated == 0 {
            for entry in studio::timeline_index(&d.parts, d.en).iter().take(4) {
                panel = panel.child(
                    self.inset()
                        .child(self.title(&entry.heading, w - 22.))
                        .child(self.subtle(&short(&entry.text, 140), w - 22.)),
                );
            }
        }
        if d.kind == Kind::Comparison && outdated == 0 {
            for finding in studio::compare(&d.parts, d.en).iter().take(4) {
                panel = panel.child(
                    self.inset()
                        .when(finding.class == studio::Comparison::Conflict, |d| {
                            d.bg(self.t.status_rev_bg)
                        })
                        .child(self.title(&finding.heading(d.en), w - 22.))
                        .child(self.subtle(&short(&finding.summary(&d.parts, d.en), 140), w - 22.)),
                );
            }
        }
        let page = st.section_page.min(d.parts.len().saturating_sub(1) / PAGE);
        for (index, part) in d.parts.iter().enumerate().skip(page * PAGE).take(PAGE) {
            let source = &part.source;
            if !valid(v, source) {
                let mut warning = self.inset().child(self.badge(
                    &format!(
                        "{} {}",
                        self.label("需复核段落", "Recheck section"),
                        index + 1
                    ),
                    true,
                ));
                if let Some(next) =
                    nb::latest(&v.snapshot, v.active_workspace_id, &d.notebook, &source.id)
                {
                    let adjusted = next.clone();
                    warning = warning
                        .child(self.body(&short(&next.snippet, 150), w - 22.))
                        .child(self.choice(
                            &format!("refresh-{index}"),
                            if part.manual.is_some() {
                                self.label("更新出处，保留手改", "Keep edits, update citation")
                            } else {
                                self.label("只更新此段", "Refresh this part")
                            },
                            true,
                            move |v, _| refresh(v, index, &adjusted, true),
                        ));
                    if part.manual.is_some() {
                        warning = warning.child(self.choice(
                            &format!("rewrite-{index}"),
                            self.label("按新依据重写", "Replace with source"),
                            false,
                            move |v, _| refresh(v, index, &next, false),
                        ));
                    }
                } else {
                    warning = warning.child(self.subtle(
                        self.label(
                            "来源已移除或不可访问，请重新选材。",
                            "Unavailable. Select new evidence.",
                        ),
                        w - 22.,
                    ));
                }
                panel = panel.child(warning);
                continue;
            }
            let mut card = self
                .inset()
                .child(self.title(&short(&part.heading, 48), w - 22.));
            if st.editing == Some(index) {
                card = card
                    .child(controls::field(
                        EDIT,
                        self.label("编辑此段", "Edit paragraph"),
                        self.t,
                        self.e.clone(),
                        self.win,
                        v,
                        Some(((w - 26.).max(112.), 5)),
                    ))
                    .child(
                        row()
                            .child(self.button(
                                "edit-apply",
                                self.label("完成", "Done"),
                                true,
                                move |v, _| apply(v, index),
                            ))
                            .child(self.choice(
                                "edit-cancel",
                                self.label("取消", "Cancel"),
                                false,
                                |v, _| {
                                    v.workbench.studio.editing = None;
                                    v.workbench.set(EDIT, "");
                                },
                            )),
                    );
            } else {
                let target = source.clone();
                card = card
                    .child(self.body(&short(part.text(), 155), w - 22.))
                    .child(
                        row()
                            .child(self.choice(
                                &format!("note-{index}"),
                                &format!("[{}]", index + 1),
                                false,
                                move |v, c| jump(v, &target, c),
                            ))
                            .when(st.editing.is_none(), |d| {
                                d.child(self.choice(
                                    &format!("edit-{index}"),
                                    self.label("编辑", "Edit"),
                                    false,
                                    move |v, _| start_edit(v, index),
                                ))
                            })
                            .when(part.manual.is_some(), |d| {
                                d.child(self.badge(self.label("手改", "Edited"), false))
                            }),
                    );
            }
            panel = panel.child(card);
        }
        if d.parts.len() > PAGE && st.editing.is_none() {
            panel = panel.child(self.pages("part", d.parts.len(), page, PAGE));
        }
        panel
    }
}
