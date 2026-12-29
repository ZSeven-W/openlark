use super::{widgets::Panel, *};
impl State {
    fn selected(&self, doc: u64, field: &delivery::Field) -> bool {
        self.picked
            .iter()
            .any(|p| p.doc == doc && p.fields.contains(field))
    }
    fn toggle(&mut self, index: usize) {
        let Some(candidate) = self.candidate.as_ref() else {
            return;
        };
        let Some(item) = candidate.fields.get(index) else {
            return;
        };
        let id = candidate.doc;
        if let Some(m) = self.picked.iter_mut().find(|m| m.doc == id) {
            if m.fields.contains(item) {
                m.fields.retain(|f| f != item);
                self.picked.retain(|p| !p.fields.is_empty());
            } else {
                // Keep source order and drop fields that no longer exist.
                m.fields = candidate
                    .fields
                    .iter()
                    .filter(|f| *f == item || m.fields.contains(*f))
                    .cloned()
                    .collect();
                m.title = candidate.title.clone();
            }
        } else {
            self.picked.push(Material {
                doc: id,
                title: candidate.title.clone(),
                kind: candidate.kind.clone(),
                fields: vec![item.clone()],
            });
        }
    }
}
impl Panel<'_> {
    pub(super) fn compose(&self) -> Div {
        let s = self.state();
        let count: usize = s.picked.iter().map(|m| m.fields.len()).sum();
        let mut settings = self.card().child(
            h_flex()
                .w_full()
                .items_center()
                .gap(9.)
                .child(crate::icons::share(18., self.t.kit.accent))
                .child(
                    div()
                        .flex_1()
                        .min_w(0.)
                        .child(self.heading(self.tr("客户与封面", "Recipient & cover"))),
                ),
        );
        settings = if let Some(d) = &s.details {
            settings
                .child(self.body(&format!(
                    "{}  ·  V{} → V{}",
                    d.entry.client,
                    d.entry.version,
                    d.entry.version + 1
                )))
                .child(self.caption(self.tr(
                    "同一客户链接，旧内容不会自动加入本版。",
                    "Same customer link. Select each field for this edition.",
                )))
        } else {
            settings.child(self.input(
                CLIENT,
                self.tr("客户名称（内部可见）", "Recipient label · private"),
            ))
        };
        settings = settings
            .child(self.input(TITLE, self.tr("交付标题（访客可见）", "Public title")))
            .child(self.input(
                NOTE,
                self.tr(
                    "版本更新说明（访客可见，选填）",
                    "Public release note · optional",
                ),
            ));
        let mut options = self
            .row()
            .child(crate::icons::clock(16., self.t.kit.text_secondary))
            .child(self.button(
                "expires",
                &format!(
                    "{} {} {}",
                    self.tr("有效期", "Valid"),
                    days(s.days),
                    self.tr("天", "days")
                ),
                false,
                |v, _| v.workbench.delivery.days = (v.workbench.delivery.days + 1) % 3,
            ))
            .child(self.button(
                "downloads",
                if s.downloads {
                    self.tr("✓ 允许下载附件", "✓ File downloads")
                } else {
                    self.tr("禁止下载附件", "No downloads")
                },
                s.downloads,
                |v, _| {
                    let s = &mut v.workbench.delivery;
                    s.downloads = !s.downloads;
                    if !s.downloads {
                        s.approved.clear();
                    }
                },
            ));
        if s.details.is_some() {
            options = options.child(self.button(
                "history",
                if s.history {
                    self.tr("✓ 保留公开历史", "✓ Keep history")
                } else {
                    self.tr("隐藏旧版本", "Hide history")
                },
                s.history,
                |v, _| v.workbench.delivery.history = !v.workbench.delivery.history,
            ));
        }
        settings=settings.child(div().w_full().h(1.).bg(self.t.border_subtle)).child(options).child(self.caption(self.tr(
            "每位客户单独生成链接，持有者可阅读和审批。最多保留 5 版，请勿转发。关闭历史不会在下次更新时重新开放已隐藏版本。",
            "Create a separate link per recipient. Anyone with it can read and review. Keep it private. Up to 5 editions. Hidden editions stay hidden.")));
        let mut body = self.column().child(settings);
        let mut docs=self.card().child(h_flex().w_full().gap(9.).items_center()
            .child(crate::icons::list_view(18.,self.t.kit.accent))
            .child(text(self.tr("选择材料","Select materials")).size(15.).weight(650).color(self.t.kit.text_primary))
            .child(self.badge(&format!("{} / 40",s.picked.len()))))
            .child(self.caption(self.tr("仅发布逐项确认的显示值。单元格按地址选择，不自动包含整列；请核对文档标题和每处引用的公开权限。",
                "Only checked values and their titles are included. Review each cell and verify permission to publish referenced values.")))
            .child(self.input(FIND,self.tr("搜索本工作区的文件","Search workspace")));
        let q = self.v.workbench.value(FIND).trim().to_lowercase();
        let items = self
            .v
            .snapshot
            .docs
            .iter()
            .filter(|m| {
                !m.trashed
                    && m.workspace_id == self.v.active_workspace_id
                    && matches!(
                        m.kind.as_str(),
                        "doc"
                            | "sheet"
                            | "slides"
                            | "base"
                            | "board"
                            | "whiteboard"
                            | "design"
                            | "wiki"
                    )
                    && (q.is_empty() || m.title.to_lowercase().contains(&q))
            })
            .collect::<Vec<_>>();
        let page = s.doc_page.min(items.len().saturating_sub(1) / PER_PAGE);
        if items.is_empty() {
            docs = docs.child(self.caption(self.tr("此处没有匹配的材料", "No matching files")))
        }
        if items.len() > PER_PAGE {
            docs = docs.child(self.pager("sources", items.len(), page, |s, p| s.doc_page = p));
        }
        for d in items.into_iter().skip(page * PER_PAGE).take(PER_PAGE) {
            let id = d.id;
            let selected = s
                .picked
                .iter()
                .find(|p| p.doc == id)
                .map_or(0, |m| m.fields.len());
            let pick = if selected > 0 {
                format!("✓ {selected}")
            } else {
                self.tr("选择", "Choose").into()
            };
            let row = self
                .row()
                .px(8.)
                .py(4.)
                .rounded(8.)
                .when(selected > 0, |r| r.bg(self.t.active_bg))
                .hover(|s| s.bg(self.t.surface_subtle))
                .child(crate::icons::file_kind(&d.kind, 19.))
                .child(
                    self.button(&format!("pick-{id}"), &pick, selected > 0, move |v, _| {
                        let mut candidate = delivery::candidates(&v.snapshot, id);
                        if let Some(m) = candidate.as_mut().filter(|m| m.kind == "sheet") {
                            m.fields
                                .retain(|field| visibility::allowed(v, id, &field.label));
                        }
                        v.workbench.delivery.candidate = candidate;
                        v.workbench.delivery.field_page = 0;
                        mode(v, Mode::Pick);
                    }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(0.)
                        .child(crate::text_wrap::wrapped_text(
                            &d.title,
                            ((self.w - 148.) / 8.).max(8.) as usize,
                            13.,
                            self.t.kit.text_primary,
                            520,
                        )),
                );
            docs = docs.child(row);
        }
        body = body.child(docs);
        if !s.picked.is_empty() {
            let mut picked = self
                .card()
                .child(self.heading(self.tr("已选内容", "Approved fields")));
            for m in &s.picked {
                let id = m.doc;
                picked = picked
                    .child(self.body(&format!("{} · {}", m.title, m.fields.len())))
                    .child(self.button(
                        &format!("drop-{id}"),
                        self.tr("移除这份材料", "Remove material"),
                        false,
                        move |v, _| v.workbench.delivery.picked.retain(|p| p.doc != id),
                    ));
            }
            body = body.child(picked);
        }
        if s.downloads {
            let mut files=self.card().child(self.heading(self.tr("可下载的云附件","Downloadable files")))
                .child(self.caption(self.tr("仅勾选允许客户下载的完整原件。文件内部属性和批注不会被清理，撤销无法收回已下载副本。","Select only approved originals. Metadata is retained. Revocation cannot recall downloaded copies.")))
                .child(self.button("load-files",self.tr("读取附件清单","Load files"),false,|v,_|request(v,"files",json!({}))));
            if s.files.len() > PER_PAGE {
                files = files
                    .child(self.pager("files", s.files.len(), s.file_page, |s, p| s.file_page = p));
            }
            for (i, file) in s
                .files
                .iter()
                .enumerate()
                .skip(s.file_page * PER_PAGE)
                .take(PER_PAGE)
            {
                let approved = s.approved.contains(file);
                files = files
                    .child(self.body(&format!("{} · {} KB", file.name, file.size.div_ceil(1024))))
                    .child(self.button(
                        &format!("file-{i}"),
                        if approved {
                            self.tr("✓ 已批准", "✓ Approved")
                        } else {
                            self.tr("允许下载", "Allow download")
                        },
                        approved,
                        move |v, _| {
                            let s = &mut v.workbench.delivery;
                            if let Some(f) = s.files.get(i) {
                                if s.approved.contains(f) {
                                    s.approved.retain(|x| x != f);
                                } else if s.approved.len() < 20 {
                                    s.approved.push(f.clone())
                                }
                            }
                        },
                    ));
            }
            body = body.child(files);
        }
        body.child(
            self.row()
                .child(self.button(
                    "preview",
                    self.tr("预览客户视角", "Preview as recipient"),
                    true,
                    |v, _| preview(v),
                ))
                .child(self.badge(&format!(
                    "{} {} · {} {}",
                    count,
                    self.tr("项", "fields"),
                    s.approved.len(),
                    self.tr("附件", "files")
                ))),
        )
    }

    pub(super) fn pick(&self) -> Div {
        let s = self.state();
        let mut body = self.column().child(self.row().child(self.button(
            "pick-done",
            self.tr("完成选择", "Done"),
            true,
            |v, _| {
                v.workbench.delivery.candidate = None;
                mode(v, Mode::Compose)
            },
        )));
        let Some(m) = &s.candidate else {
            return body.child(self.caption(self.tr("材料不可用", "Source unavailable")));
        };
        body=body.child(self.heading(&m.title)).child(self.caption(self.tr(
            "下列内容只在勾选后发布。已排除内部评论、公式原文、演讲者笔记、隐藏图层与原始链接。最多列出 4096 个可选字段。",
            "Only selected values will be released. No internal comments, formula code, speaker notes, hidden layers or source links. Up to 4096 eligible fields.")));
        if m.fields.is_empty() {
            return body.child(
                self.caption(self.tr("未找到可以安全投影的显示值", "No eligible display values")),
            );
        }
        if m.fields.len() > PER_PAGE {
            body = body.child(self.pager("fields", m.fields.len(), s.field_page, |s, p| {
                s.field_page = p
            }));
        }
        for (i, f) in m
            .fields
            .iter()
            .enumerate()
            .skip(s.field_page * PER_PAGE)
            .take(PER_PAGE)
        {
            let checked = s.selected(m.doc, f);
            body = body.child(
                self.card()
                    .p(10.)
                    .when(checked, |d| d.bg(self.t.active_bg))
                    .child(self.field(f))
                    .child(self.button(
                        &format!("field-{i}"),
                        if checked {
                            self.tr("✓ 已选择", "✓ Selected")
                        } else {
                            self.tr("加入交付", "Include")
                        },
                        checked,
                        move |v, _| v.workbench.delivery.toggle(i),
                    )),
            )
        }
        body.child(self.button(
            "pick-back",
            self.tr("返回交付设置", "Back to details"),
            false,
            |v, _| mode(v, Mode::Compose),
        ))
    }

    pub(super) fn preview(&self) -> Div {
        let s = self.state();
        let mut body=self.column().child(self.heading(self.tr("发布前核对","Review before publishing")))
            .child(self.caption(self.tr("访客会看到下列固定副本。内部编辑不会自动传给客户。请检查是否包含隐藏列的值、私人信息或无权发布的引用。","This is a frozen copy. Check hidden column values, private details and referenced information before sending.")));
        if s.history {
            if let Some(details) = &s.details {
                let versions = details
                    .record
                    .editions
                    .iter()
                    .rev()
                    .take(delivery::HISTORY - 1)
                    .filter(|e| e.version >= details.record.public_from)
                    .map(|e| format!("V{}", e.version))
                    .collect::<Vec<_>>()
                    .join(" • ");
                body = body.child(self.caption(&format!(
                    "{}  {versions}",
                    self.tr("客户还可访问", "Also visible")
                )));
            }
        }
        if let Some(content) = &s.preview {
            body = body.child(self.contents(content));
        }
        body = body.child(self.caption(&format!(
            "{} · {} {}",
            self.v.workbench.value(CLIENT),
            days(s.days),
            self.tr("天", "days")
        )));
        let mut row = self.row().child(self.button(
            "edit",
            self.tr("返回修改", "Edit"),
            false,
            |v, _| mode(v, Mode::Compose),
        ));
        if self.v.web_storage {
            row = row.child(self.button(
                "publish",
                self.tr("确认发布此版", "Publish edition"),
                true,
                |v, _| publish(v),
            ));
        }
        body.child(row)
    }
}
