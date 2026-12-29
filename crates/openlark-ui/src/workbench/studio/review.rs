use super::{
    widgets::{col, row, Ui},
    *,
};
use crate::icons;

impl Ui<'_> {
    fn back(&self) -> Div {
        self.choice(
            "back",
            self.label("返回工作室", "Back to Studio"),
            false,
            |v, _| {
                let st = &mut v.workbench.studio;
                st.history = false;
                st.approved = None;
                v.workbench.scroll = 0.;
                v.workbench.status.clear();
            },
        )
    }

    pub fn review(&self) -> Div {
        let v = self.v;
        let en = english(v);
        let Some(out) = approved(v) else {
            return self.card().child(self.back()).child(self.title(
                self.label(
                    "预览已失效，请返回复核来源。",
                    "This preview expired. Check your sources.",
                ),
                self.w - 35.,
            ));
        };
        let draft = self.st.draft.as_ref().unwrap();
        let mut actions = row().gap(6.);
        for (id, label, target) in [
            ("doc", self.label("文档", "Document"), Target::Document),
            ("sheet", self.label("表格", "Sheet"), Target::Sheet),
            ("board", self.label("白板", "Board"), Target::Board),
            ("slides", self.label("演示稿", "Slides"), Target::Slides),
            ("tasks", self.label("任务清单", "Task list"), Target::Tasks),
        ] {
            actions = actions.child(
                h_flex()
                    .items_center()
                    .gap(2.)
                    .child(icons::file_kind(target.kind(), 16.))
                    .child(self.choice(
                        &format!("save-{id}"),
                        label,
                        target == Target::Document,
                        move |v, c| commit(v, c, target),
                    )),
            );
        }
        let mut exports = row();
        for f in FileFormat::ALL {
            exports = exports.child(self.button(
                &format!("export-{}", f.suffix()),
                f.label(),
                false,
                move |v, _| export(v, f),
            ));
        }
        let wide = self.w >= 800.;
        let side = if wide {
            (self.w * 0.36).clamp(300., 420.)
        } else {
            self.w
        };
        let main = if wide { self.w - side - 16. } else { self.w };
        let width = main - 38.;
        let side_text = side - 38.;
        let omitted = &draft.omitted;
        let mut gate=self.card()
            .gap(8.).child(row().child(icons::shield(18.,self.t.kit.accent))
                .child(controls::caption(self.label("收件人预览","Recipient preview"),15.,650,self.t.kit.text_primary))
                .child(self.badge(out.audience.label(en),out.audience==Audience::Research)))
            .child(self.title(&out.title,width))
            .child(self.body(match out.audience{
                Audience::Research=>self.label("仅个人使用。可能含代码和私有材料，保存会把选中的文字复制进当前工作区。","Personal only. May include code and private material. Saving copies selected text into this workspace."),
                Audience::Product=>self.label("仅团队内部使用。已排除私人文档、代码及非可见字段。","Team only. Private documents, code and non-visible fields excluded."),
                Audience::Client=>self.label("仅限允许外发的文字。请核对所有段落和出处后再交付。","Externally approved text only. Review all sections and citations before delivery."),
            },width))
            .child(self.subtle(&format!("{} {}   ·   {} {}   ·   {} {}",
                draft.parts.len(), self.label("条引用","sources"),
                omitted.restricted,self.label("条受限","restricted"),
                omitted.opaque,self.label("条含非可见字段或附件","opaque fields or files")),width))
            .child(self.subtle(self.label("客户与产品版排除整表、隐藏列、附件、代码、媒体和演讲者备注。","Client and product editions exclude sheets, hidden columns, files, code, media and speaker notes."),width));
        for warning in out.warnings(en) {
            gate = gate.child(self.subtle(warning, width));
        }
        let mut sheet = self.card().w(main).flex_shrink_0().gap(14.);
        let start = self.st.preview_page * PAGE;
        for (index, r) in out.rows.iter().enumerate().skip(start).take(PAGE) {
            sheet = sheet.child(
                col()
                    .gap(7.)
                    .when(index > start, |d| d.child(self.line()))
                    .child(
                        row()
                            .gap(8.)
                            .child(self.badge(&format!("{:02}", index + 1), false))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(0.)
                                    .child(self.title(&r.heading, width - 56.)),
                            ),
                    )
                    .child(self.body(&r.text, width))
                    .child(self.subtle(&r.citation, width)),
            );
        }
        if out.rows.len() > PAGE {
            sheet = sheet.child(self.pages("proof", out.rows.len(), self.st.preview_page, PAGE));
        }
        let mut root = self
            .card()
            .w(side)
            .flex_shrink_0()
            .gap(14.)
            .child(self.heading(4, self.label("另存为副本", "Save a copy")))
            .child(actions)
            .child(self.line())
            .child(self.heading(6, self.label("导出文件", "Export")))
            .child(exports)
            .child(self.line())
            .child(
                row()
                    .gap(4.)
                    .child(icons::play(16., self.t.memory_accent))
                    .child(self.choice(
                        "media",
                        self.label("生成讲解与字幕", "Narrate sections"),
                        true,
                        handoff,
                    )),
            );
        root = root.child(self.subtle(
            self.label(
                "讲解沿用段落、手改内容和原始引用，不含索引与对比汇总。最多 12 段，每段标题 64 字、正文 480 字。需再次审核讲稿，只有客户版可申请外部语音。",
                "Includes edits and citations, excluding indexes and comparison summaries. Up to 12 chapters, 64 characters per title and 480 per script. Review again before playback. External speech requires a client edition.",
            ),
            side_text,
        ));
        if out.audience == Audience::Client {
            root=root.child(self.line()).child(col()
                .child(self.title(self.label("冻结本次交付","Freeze this edition"),side_text))
                .child(self.subtle(self.label("创建独立副本，在客户交付页指定收件人并再次预览。不会自动发布，已有签收版本不变。","Create a separate copy. Select the recipient and preview in Delivery. Existing editions stay unchanged."),side_text))
                .child(row().child(self.button("deliver",self.label("保存并核对交付","Save and review delivery"),true,|v,c|commit(v,c,Target::Delivery)))));
        }
        let columns = if wide {
            h_flex().items_start().w_full().min_w(0.)
        } else {
            col()
        };
        let main_content = col().w(main).child(gate).child(sheet);
        col()
            .id("studio-review-panel")
            .gap(12.)
            .child(row().child(self.back()))
            .child(columns.gap(16.).child(main_content).child(root))
    }

    pub fn history(&self) -> Div {
        let v = self.v;
        let mut saved = studio::history(&v.snapshot, v.active_workspace_id);
        saved.retain(|r| r.notebook == v.workbench.notebook);
        saved.reverse();
        let mut root = col().child(
            row()
                .child(self.back())
                .child(div().flex_1())
                .child(icons::clock(17., self.t.kit.text_secondary))
                .child(controls::caption(
                    self.label("本笔记本的成果", "Saved work"),
                    14.,
                    600,
                    self.t.kit.text_primary,
                ))
                .child(self.badge(&saved.len().to_string(), false)),
        );
        if saved.is_empty() {
            return root.child(self.card().child(self.subtle(
                self.label(
                    "成果保存后会在这里列出引用及版本状态。",
                    "Saved work will show its citation status here.",
                ),
                self.w - 50.,
            )));
        }
        let references =
            nb::current_refs(&v.snapshot, v.active_workspace_id, &v.workbench.notebook);
        let page = self
            .st
            .preview_page
            .min(saved.len().saturating_sub(1) / PAGE);
        for (index, record) in saved.iter().enumerate().skip(page * PAGE).take(PAGE) {
            let id = record.doc_id;
            let changed = record
                .sources
                .iter()
                .filter(|s| !references.contains(*s))
                .count();
            let mut card = self
                .card()
                .child(
                    row()
                        .gap(10.)
                        .child(icons::file_kind(record.target.kind(), 20.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(0.)
                                .child(self.title(&record.title, self.w - 90.)),
                        ),
                )
                .child(
                    row()
                        .child(self.badge(record.audience.label(english(v)), false))
                        .child(self.badge(
                            &format!(
                                "{} {}",
                                record.sources.len(),
                                self.label("条引用", "citations")
                            ),
                            false,
                        ))
                        .when(changed > 0, |d| {
                            d.child(self.badge(
                                &format!("{changed} {}", self.label("条待复核", "to recheck")),
                                true,
                            ))
                        })
                        .when(record.frozen, |d| {
                            d.child(self.badge(self.label("独立交付副本", "Delivery copy"), false))
                        }),
                );
            card = card.child(
                row()
                    .child(icons::eye(16., self.t.kit.accent))
                    .child(self.choice(
                        &format!("open-{index}"),
                        self.label("打开副本", "Open copy"),
                        true,
                        move |v, c| {
                            if v.snapshot.docs.iter().any(|d| {
                                d.id == id && d.workspace_id == v.active_workspace_id && !d.trashed
                            }) {
                                v.close_project(c);
                                v.open_doc(id, c)
                            }
                        },
                    )),
            );
            root = root.child(card);
        }
        if saved.len() > PAGE {
            root = root.child(self.pages("proof", saved.len(), page, PAGE));
        }
        root
    }
}
