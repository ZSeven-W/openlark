use super::*;
use crate::icons;
use nb::Edition;

pub(super) fn save_batch(v: &mut View) {
    let files = std::mem::take(&mut v.workbench.notebooks.preview);
    match nb::ImportTask::begin(
        &v.snapshot,
        v.active_workspace_id,
        &v.workbench.notebook,
        files,
    ) {
        Ok(task) => v.workbench.notebooks.parse = Some(task),
        Err(error) => v.workbench.status = error,
    }
}

pub(super) fn advance(v: &mut View) {
    let Some(mut task) = v.workbench.notebooks.parse.take() else {
        return;
    };
    if task.workspace != v.active_workspace_id || task.notebook != v.workbench.notebook {
        return;
    }
    if !task.advance() {
        v.workbench.notebooks.parse = Some(task);
        return;
    }
    match task.commit(&mut v.snapshot, v.workbench.remaining) {
        Ok(report) => {
            let n = &mut v.workbench.notebooks;
            n.preview.clear();
            n.warnings.extend(report.warnings);
            n.import = false;
            n.offset = 0;
            n.answer = None;
            v.workbench.evidence.clear();
            v.workbench.status = format!(
                "{} {} · {} {}",
                tr(v, "新增版本", "New versions"),
                report.added,
                tr(v, "已跳过重复项", "Duplicates skipped"),
                report.duplicates
            )
        }
        Err(err) => v.workbench.status = err,
    }
}

fn service(v: &mut View) -> Outcome<()> {
    let target = v
        .workbench
        .notebooks
        .consent
        .take()
        .ok_or("Select a source")?;
    let w = v.active_workspace_id;
    let lib = Library::read(&v.snapshot, w);
    let b = lib.get(&v.workbench.notebook)?;
    let src = b
        .sources
        .iter()
        .find(|s| s.id == target.source && s.included && s.pinned.is_none())
        .ok_or("Source unavailable")?;
    let entry = src
        .revisions
        .last()
        .filter(|e| e.revision == target.revision && !b.excludes(&e.path))
        .ok_or("Source changed. Confirm again.")?;
    let data = nb::source_data(&v.snapshot, w, entry).ok_or("Source unavailable")?;
    let ext = entry
        .path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpeg" | "jpg" => "image/jpeg",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        _ => "application/octet-stream",
    };
    let payload = if entry.kind == "transcript" {
        json!({"audioBase64":data,"mime":mime})
    } else {
        json!({"imageBase64":data,"mime":mime})
    };
    if v.workbench.busy {
        return Err("Wait until the current operation finishes".into());
    }
    let job = json!({"url":target.address,"key":v.workbench.value("nb-service-key").trim(),"request":payload});
    v.workbench.set("nb-service-key", "");
    request(v, "recognize", job, &target.source, &target.revision);
    Ok(())
}

impl Frame<'_> {
    pub(super) fn creator(&self) -> Div {
        let mut choices = row();
        for (i, access) in ["private", "team", "external"].iter().enumerate() {
            choices = choices.child(self.button(
                &format!("nb-access-{i}"),
                self.scope(access),
                self.state().audience == i,
                move |v, _| v.workbench.notebooks.audience = i,
            ))
        }
        self.panel()
            .id("nb-create-panel")
            .gap(13.)
            .child(
                row()
                    .child(icons::wiki(18., self.t.kit.accent))
                    .child(self.label(self.l("新建项目笔记本", "Create a project notebook"))),
            )
            .child(surface::rule(self.t))
            .child(self.input("nb-title", self.l("笔记本名称", "Notebook name")))
            .child(
                row().child(
                    text(self.l("研究成果的读者", "Audience"))
                        .size(13.)
                        .weight(600)
                        .color(self.t.kit.text_secondary),
                ),
            )
            .child(choices)
            .child(self.note(self.l(
                "范围限制研究成果可面向的受众。团队成员和外部访问仍需另行授权。",
                "Audience limits reuse. Grant team or external access separately.",
            )))
            .child(
                row()
                    .child(self.button(
                        "nb-create",
                        self.l("创建并选择来源", "Create and add sources"),
                        true,
                        |v, _| {
                            let w = v.active_workspace_id;
                            let mut lib = Library::read(&v.snapshot, w);
                            let audience =
                                ["private", "team", "external"][v.workbench.notebooks.audience];
                            match lib
                                .create(v.workbench.value("nb-title"), audience)
                                .and_then(|key| lib.write(&mut v.snapshot, w).map(|_| key))
                            {
                                Ok(id) => {
                                    select(v, &id);
                                    change_tab(v, Tab::Sources);
                                    v.workbench.notebooks.picker = true;
                                }
                                Err(err) => v.workbench.status = err,
                            }
                        },
                    ))
                    .child(
                        self.link("nb-cancel", self.l("取消", "Cancel"), false, |v, _| {
                            v.workbench.notebooks.new_book = false
                        }),
                    ),
            )
    }

    pub(super) fn sources(&self, b: Option<&Book>) -> Div {
        let Some(book) = b else {
            return col().gap(15.).child(self.panel()
                .child(row().child(surface::glyph(surface::STACK,self.t.kit.accent)).child(self.label(self.l("当前工作区","Current workspace")))
                    .child(div().flex_1()).child(self.link("nb-create-empty",self.l("限定检索范围","Choose a subset"),true,|v,_|v.workbench.notebooks.new_book=true)))
                .child(self.note(self.l("默认检索可用的工作区文档。创建笔记本后可手动勾选来源、导入资料和固定版本。","Search available workspace documents or create a notebook to select sources, import files and pin versions."))))
                .child(self.picker(None));
        };
        let n = self.state();
        let mut panel = col().gap(13.).child(
            row()
                .gap(9.)
                .child(self.button(
                    "nb-pick",
                    self.l("工作区文档", "Workspace files"),
                    n.picker,
                    |v, _| {
                        let n = &mut v.workbench.notebooks;
                        n.picker = !n.picker;
                        n.import = false;
                        n.offset = 0;
                    },
                ))
                .child(self.button(
                    "nb-import",
                    self.l("导入资料", "Add material"),
                    n.import,
                    |v, _| {
                        let n = &mut v.workbench.notebooks;
                        n.import = !n.import;
                        n.picker = false;
                        n.offset = 0;
                    },
                ))
                .child(div().flex_1())
                .child(self.link(
                    "nb-research",
                    self.l("开始提问  →", "Ask a question  →"),
                    true,
                    |v, _| change_tab(v, Tab::Ask),
                )),
        );
        if let Some(task) = &n.parse {
            let (done, total) = task.progress();
            return panel.child(
                self.panel()
                    .child(self.label(&format!(
                        "{} {done} / {total}",
                        self.l("正在解析", "Parsing")
                    )))
                    .child(row().child(self.button(
                        "nb-stop",
                        self.l("取消导入", "Cancel import"),
                        false,
                        |v, _| v.workbench.notebooks.parse = None,
                    ))),
            );
        }
        if n.picker {
            return panel.child(self.picker(Some(book)));
        }
        if n.import || !n.preview.is_empty() {
            panel = panel.child(self.import_panel())
        }
        if !n.warnings.is_empty() {
            for msg in n.warnings.iter().take(3) {
                panel = panel.child(self.note(msg))
            }
        }
        if !n.preview.is_empty() {
            return panel;
        }
        if book.sources.is_empty() {
            return panel.child(
                self.panel()
                    .py(28.)
                    .items_center()
                    .child(icons::wiki(26., self.t.kit.accent))
                    .child(self.label(self.l("还没有来源", "No sources yet")))
                    .child(
                        text(self.l(
                            "选择工作区文档，或导入文件。",
                            "Choose a document or import files.",
                        ))
                        .size(13.)
                        .color(self.t.kit.text_secondary),
                    ),
            );
        }
        let mut folder = self
            .panel()
            .child(
                row()
                    .child(icons::folder_color(17.))
                    .child(self.label(self.l("排除目录", "Excluded folders"))),
            )
            .child(self.input(
                "nb-folder",
                self.l(
                    "排除目录，例如 资料/旧版",
                    "Exclude folder, e.g. Design/Archived",
                ),
            ))
            .child(row().child(self.link(
                "nb-exclude",
                self.l("排除目录", "Exclude folder"),
                false,
                |v, _| {
                    if let Err(err) =
                        edit_book(v, |v, b| b.toggle_folder(v.workbench.value("nb-folder")))
                    {
                        v.workbench.status = err
                    } else {
                        v.workbench.set("nb-folder", "")
                    }
                },
            )));
        for path in &book.excluded {
            let key = path.clone();
            folder = folder.child(row().child(self.button(
                &format!("nb-restore-{path}"),
                &format!("× {}", short(path, 21)),
                false,
                move |v, _| {
                    if let Err(err) = edit_book(v, |_, b| b.toggle_folder(&key)) {
                        v.workbench.status = err
                    }
                },
            )));
        }
        panel = panel.child(folder);
        let mut list = nb::inspect(&self.v.snapshot, self.workspace(), book);
        let issues = list.iter().filter(|s| s.needs_review()).count();
        let selected = list
            .iter()
            .filter(|x| x.included && !x.excluded && x.error.is_empty())
            .count();
        panel = panel.child(
            row()
                .child(self.label(&format!(
                    "{} {selected} / {}",
                    self.l("已启用", "Enabled"),
                    list.len()
                )))
                .child(self.button(
                    "nb-issues",
                    &format!("{} {issues}", self.l("待核对", "Needs review")),
                    n.issues_only,
                    |v, _| {
                        let n = &mut v.workbench.notebooks;
                        n.issues_only = !n.issues_only;
                        n.offset = 0;
                    },
                ))
                .child(div().flex_1())
                .child(self.link(
                    "nb-sync",
                    self.l("检查来源", "Check sources"),
                    false,
                    |v, _| {
                        if let Err(err) = edit_book(v, |v, b| {
                            let statuses = nb::inspect(&v.snapshot, v.active_workspace_id, b);
                            for (src, status) in b.sources.iter_mut().zip(statuses) {
                                if src.doc_id != 0 && status.error.is_empty() && !status.excluded {
                                    src.title = status.title;
                                    src.synced = hub::now();
                                    if !status.fixed {
                                        src.checked_revision = status.revision;
                                    }
                                }
                            }
                            Ok(())
                        }) {
                            v.workbench.status = err
                        } else {
                            v.workbench.status = tr(
                                v,
                                "已核对工作区版本。外部文件需重新导入以更新。",
                                "Workspace checked. Reimport external files to update.",
                            )
                            .into()
                        }
                    },
                )),
        );
        if n.issues_only {
            list.retain(nb::Status::needs_review);
            if list.is_empty() {
                return panel.child(self.note(self.l("没有待核对的资料。", "No pending issues.")));
            }
        }
        if list.len() > 10 || n.offset > 0 {
            panel = panel.child(self.pager(list.len(), 10))
        }
        for status in list.iter().skip(n.offset).take(10) {
            if let Some(src) = book.sources.iter().find(|s| s.id == status.source) {
                panel = panel.child(self.source(status, src));
            }
        }
        panel
    }

    fn picker(&self, b: Option<&Book>) -> Div {
        let filter = self.v.workbench.value("nb-filter").trim().to_lowercase();
        let docs = nb::catalog(&self.v.snapshot, self.workspace())
            .into_iter()
            .filter(|(_, s)| s.to_lowercase().contains(&filter))
            .collect::<Vec<_>>();
        let mut d = self
            .panel()
            .id("nb-picker")
            .child(
                row()
                    .child(icons::wiki(17., self.t.kit.accent))
                    .child(self.label(self.l("工作区文档", "Workspace documents")))
                    .child(self.badge(&docs.len().to_string())),
            )
            .child(self.input("nb-filter", self.l("筛选文档路径", "Filter by path")));
        if let Some(book) = b {
            let ids = docs
                .iter()
                .filter(|(id, _)| !book.sources.iter().any(|s| s.doc_id == *id))
                .map(|p| p.0)
                .collect::<Vec<_>>();
            let amount = ids.len();
            let mut actions = row().child(self.button(
                "nb-picker-close",
                self.l("完成选择", "Done"),
                true,
                |v, _| {
                    v.workbench.notebooks.picker = false;
                    v.workbench.notebooks.offset = 0;
                },
            ));
            if (1..=nb::MAX_SOURCES).contains(&amount) {
                actions = actions.child(self.button(
                    "nb-all",
                    &format!("{} {amount}", self.l("添加匹配项", "Add matches")),
                    false,
                    move |v, _| {
                        if let Err(err) = edit_book(v, |v, b| {
                            for id in &ids {
                                b.attach(&v.snapshot, v.active_workspace_id, *id)?
                            }
                            Ok(())
                        }) {
                            v.workbench.status = err
                        }
                    },
                ))
            }
            d = d.child(actions)
        }
        if docs.is_empty() {
            return d.child(self.note(self.l("没有匹配的文档。", "No matching documents.")));
        }
        if docs.len() > 12 || self.state().offset > 0 {
            d = d.child(self.pager(docs.len(), 12))
        }
        for &(id, ref path) in docs.iter().skip(self.state().offset).take(12) {
            let t = self.t;
            let mut line = row()
                .py(5.)
                .px(6.)
                .rounded(7.)
                .hover(move |s| s.bg(t.hover_bg))
                .child(icons::doc_color(17.))
                .child(
                    text(short(path, ((self.w - 178.) / 14.).max(5.) as usize))
                        .size(14.)
                        .weight(500)
                        .color(t.kit.text_primary),
                )
                .child(div().flex_1());
            if let Some(book) = b {
                let added = book.sources.iter().any(|s| s.doc_id == id);
                line = line.child(self.link(
                    &format!("nb-doc-{id}"),
                    if added {
                        self.l("已添加", "Added")
                    } else {
                        self.l("＋ 添加", "Add")
                    },
                    !added,
                    move |v, _| {
                        if added {
                            return;
                        }
                        if let Err(err) =
                            edit_book(v, |v, b| b.attach(&v.snapshot, v.active_workspace_id, id))
                        {
                            v.workbench.status = err
                        }
                    },
                ))
            }
            d = d.child(surface::rule(self.t)).child(line);
        }
        d
    }

    fn source(&self, status: &nb::Status, src: &nb::Source) -> Div {
        let key = &src.id;
        let t = if status.title.is_empty() {
            self.l("来源已失效", "Unavailable")
        } else {
            &status.title
        };
        let active = src.included && !status.excluded;
        let k = key.clone();
        let mut buttons = row().child(self.button(
            &format!("nb-toggle-{key}"),
            if src.included {
                self.l("已勾选", "Included")
            } else {
                self.l("未勾选", "Excluded")
            },
            active,
            move |v, _| {
                if let Err(err) = edit_book(v, |_, b| {
                    let source = b.source(&k)?;
                    source.included = !source.included;
                    Ok(())
                }) {
                    v.workbench.status = err
                }
            },
        ));
        if !status.revision.is_empty() && status.error.is_empty() {
            let k = key.clone();
            let rev = (!status.fixed).then(|| status.revision.clone());
            buttons = buttons.child(self.link(
                &format!("nb-pin-{key}"),
                if status.fixed {
                    self.l("取消固定", "Unpin")
                } else {
                    self.l("固定此版本", "Pin version")
                },
                false,
                move |v, _| {
                    if let Err(err) = edit_book(v, |v, b| {
                        b.pin(&v.snapshot, v.active_workspace_id, &k, rev.as_deref())
                    }) {
                        v.workbench.status = err
                    }
                },
            ));
        }
        let k = key.clone();
        buttons = buttons.child(div().flex_1()).child(self.link(
            &format!("nb-details-{key}"),
            self.l("详情", "Details"),
            false,
            move |v, _| {
                let n = &mut v.workbench.notebooks;
                n.opened = if n.opened.as_ref() == Some(&k) {
                    None
                } else {
                    Some(k.clone())
                };
                n.consent = None;
            },
        ));
        let mut d = self.panel().child(
            row()
                .child(icons::doc_color(18.))
                .child(self.label(t))
                .when(status.unchecked, |d| {
                    d.child(self.badge(self.l("版本有变化", "Version changed")))
                })
                .when(status.changed, |d| {
                    d.child(self.badge(self.l("已锁定旧版", "Older pin")))
                })
                .when(status.excluded, |d| {
                    d.child(self.badge(self.l("目录已排除", "Folder excluded")))
                })
                .when(status.duplicate, |d| {
                    d.child(self.badge(self.l("内容重复", "Duplicate")))
                }),
        );
        let last = chrono_stamp(status.synced);
        d = d
            .child(self.note(&format!(
                "{} {last} · {} {} · {}",
                self.l("上次同步", "Last sync"),
                status.count,
                self.l("段", "passages"),
                if status.error.is_empty() {
                    short(&status.revision, 12)
                } else {
                    status.error.clone()
                }
            )))
            .child(surface::rule(self.t))
            .child(buttons);
        if status.needs_review() {
            d = d.child(self.repair(status, src));
        }
        if self.state().opened.as_ref() != Some(key) {
            return d;
        }
        let mut actions = row();
        let k = key.clone();
        actions = actions.child(self.button(
            &format!("nb-remove-{key}"),
            self.l("移出笔记本", "Remove source"),
            false,
            move |v, _| {
                if let Err(err) = edit_book(v, |_, b| {
                    b.sources.retain(|s| s.id != k);
                    Ok(())
                }) {
                    v.workbench.status = err
                }
                v.workbench.notebooks.offset = 0;
            },
        ));
        if status.title.is_empty() || status.excluded {
            return d.child(actions);
        }
        d = d.child(self.note(&format!(
            "{} · {} · {}",
            status.path, status.owner, status.date
        )));
        for (index, edition) in src.revisions.iter().enumerate().rev() {
            if edition.revision == status.revision {
                continue;
            }
            let rev = edition.revision.clone();
            let k = key.clone();
            actions = actions.child(self.button(
                &format!("nb-ver-{index}"),
                &format!("{} {}", self.l("固定", "Pin"), short(&rev, 10)),
                false,
                move |v, _| {
                    if let Err(err) = edit_book(v, |v, b| {
                        b.pin(&v.snapshot, v.active_workspace_id, &k, Some(&rev))
                    }) {
                        v.workbench.status = err
                    }
                },
            ))
        }
        d = d.child(actions);
        if src.doc_id == 0 && active {
            if let Some(edition) = src.revisions.iter().find(|e| e.revision == status.revision) {
                d = d.child(row().child(self.download(edition)));
                if !status.fixed && matches!(edition.kind.as_str(), "transcript" | "pdf" | "image")
                {
                    d = d.child(self.recognize(src, edition))
                }
            }
        }
        d
    }

    pub(super) fn download(&self, edition: &Edition) -> Div {
        let src = edition.clone();
        self.button(
            "nb-download",
            self.l("保存原文件", "Save original"),
            false,
            move |v, _| {
                if let Some(data) = nb::source_data(&v.snapshot, v.active_workspace_id, &src) {
                    request(v, "save", json!({"path":src.path,"data":data}), "", "");
                } else {
                    invalid(v)
                }
            },
        )
    }

    fn recognize(&self, src: &nb::Source, edition: &Edition) -> Div {
        let mut panel = col();
        if let Some(consent) = &self.state().consent {
            if consent.source == src.id {
                return panel
                    .child(self.note(&format!(
                        "{} {} → {}",
                        self.l("将发送完整原文件", "Send the original file"),
                        consent.title,
                        consent.address
                    )))
                    .child(
                        row()
                            .child(self.button(
                                "nb-confirm-send",
                                self.l("授权本次发送", "Allow this request"),
                                true,
                                |v, _| {
                                    if let Err(err) = service(v) {
                                        v.workbench.status = err
                                    }
                                },
                            ))
                            .child(self.button(
                                "nb-no-send",
                                self.l("取消", "Cancel"),
                                false,
                                |v, _| {
                                    v.workbench.notebooks.consent = None;
                                    v.workbench.set("nb-service-key", "")
                                },
                            )),
                    );
            }
        }
        let id = src.id.clone();
        let rev = edition.revision.clone();
        let title = src.title.clone();
        panel=panel.child(self.note(if edition.kind=="transcript" {
            self.l("语音转写服务接收 JSON 的 audioBase64、mime，返回 text 或带秒数的 segments。","Transcription receives audioBase64 and mime. Return text or timestamped segments in seconds.")
        }else{
            self.l("OCR 服务接收 JSON 的 imageBase64、mime，返回 text 或逐页 pages。","OCR receives imageBase64 and mime. Return text or pages.")
        }));
        panel
            .child(self.input(
                "nb-service",
                self.l("识别服务 HTTPS 地址", "Recognition endpoint (HTTPS)"),
            ))
            .child(self.input(
                "nb-service-key",
                self.l("本次密钥，可选", "Optional one-time API key"),
            ))
            .child(row().child(self.button(
                "nb-check-send",
                self.l("核对接收方", "Review destination"),
                false,
                move |v, _| {
                    let address = v.workbench.value("nb-service").trim().to_owned();
                    if !address.starts_with("https://")
                        || address.contains('@')
                        || address.len() > 240
                    {
                        v.workbench.status =
                            tr(v, "请输入 HTTPS 地址。", "Enter an HTTPS URL.").into();
                        return;
                    }
                    v.workbench.notebooks.consent = Some(Consent {
                        source: id.clone(),
                        revision: rev.clone(),
                        title: title.clone(),
                        address,
                    });
                },
            )))
    }

    fn import_panel(&self) -> Div {
        let n = self.state();
        let mut panel = self
            .panel()
            .child(
                row()
                    .child(icons::upload_tray(18., self.t.kit.accent))
                    .child(self.label(self.l("添加外部资料", "Add sources"))),
            )
            .child(surface::rule(self.t));
        if !n.preview.is_empty() {
            let bytes = n.preview.iter().map(|item| item.data.len()).sum::<usize>();
            panel=panel.child(self.note(&format!("{} {} · {} KiB",n.preview.len(),self.l("个文件","files"),bytes.div_ceil(1024))))
                .child(self.note(self.l("确认后会将原文件与索引保存在工作区，并按当前工作区设置同步。","Confirmation stores originals and text in this workspace and syncs with its settings.")));
            for f in n.preview.iter().take(8) {
                panel = panel.child(self.note(&short(&f.path, 64)))
            }
            return panel.child(
                row()
                    .child(self.button(
                        "nb-commit",
                        self.l("确认导入", "Import"),
                        true,
                        |v, _| save_batch(v),
                    ))
                    .child(
                        self.button("nb-discard", self.l("取消", "Cancel"), false, |v, _| {
                            let n = &mut v.workbench.notebooks;
                            n.preview.clear();
                            n.warnings.clear()
                        }),
                    ),
            );
        }
        panel.child(self.note(self.l("支持 PDF、HTML、Office、Markdown、代码、字幕、图片和音视频。录音或视频与同名 SRT / VTT 一起选择，优先使用字幕。","PDF, HTML, Office, Markdown, code, subtitles, images and media. Select matching SRT / VTT files with your recording to use captions first.")))
            .child(row().child(self.button("nb-files",self.l("选择文件","Choose files"),false,|v,_|request(v,"files",Value::Null,"","")))
                .child(self.button("nb-md",self.l("Markdown 目录","Markdown folder"),false,|v,_|request(v,"folder",Value::Null,"",""))))
            .child(self.input("nb-url",self.l("网页地址 · https://","Web page · https://")))
            .child(row().child(self.button("nb-capture",self.l("读取网页快照","Capture page"),false,|v,_|{
                let url=v.workbench.value("nb-url").trim().to_owned();
                let Some(host)=url.strip_prefix("https://").and_then(|u|u.split('/').next()).filter(|u|!u.contains(['@','?',':'])&&!u.is_empty()) else {v.workbench.status=tr(v,"请使用不含凭据的 HTTPS 地址。","Use an HTTPS address without credentials.").into();return};
                let name=format!("{}-{}.html",short(host,50),&hub::digest(&url)[..12]);
                request(v,"capture",json!({"url":url,"name":name}),"","");
            })))
            .child(self.note(self.l("网页需允许跨域读取。也可选择已保存的 HTML 快照。","Web capture requires CORS. You can import saved HTML instead.")))
    }
}

fn chrono_stamp(unix: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp(unix, 0)
        .map(|t| t.format("%m-%d %H:%M UTC").to_string())
        .unwrap_or_else(|| "—".into())
}
