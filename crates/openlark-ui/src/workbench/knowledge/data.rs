use super::*;
use std::collections::BTreeMap;

fn field_type(ui: &Frame<'_>, k: FieldType) -> &'static str {
    match k {
        FieldType::Text => ui.l("文本", "Text"),
        FieldType::Number => ui.l("数字", "Number"),
        FieldType::Date => ui.l("日期", "Date"),
        FieldType::Person => ui.l("人员", "Person"),
        FieldType::Status => ui.l("状态", "Status"),
        FieldType::Tags => ui.l("标签", "Tags"),
        FieldType::List => ui.l("列表", "List"),
        FieldType::Boolean => ui.l("布尔", "Boolean"),
        FieldType::Raw => ui.l("保留原文", "Original"),
    }
}

pub fn fields(ui: &Frame<'_>) -> Div {
    let p = ui.page();
    if p.meta.kind != "doc" || p.path.ends_with(".base") {
        return ui.caption(ui.l("请选择 Markdown 文档", "Select a Markdown note"));
    }
    let id = ui.id;
    let mut root = column();
    let mut panel = ui
        .panel()
        .child(ui.heading(ui.l("文档属性", "Note properties")));
    let props = &p.doc.properties;
    if props.fields.is_empty() {
        panel = panel.child(ui.caption(ui.l(
            "从文件开头的 YAML 读取属性，或在此添加新字段。",
            "Read frontmatter fields or add one here.",
        )));
    }
    for (i, (key, f)) in props.fields.iter().enumerate() {
        let name = key.clone();
        let kind = f.kind;
        let value = if matches!(kind, FieldType::List | FieldType::Tags) {
            serde_json::to_string(&f.values).unwrap_or_default()
        } else {
            props.value(key)
        };
        let label = if props.issues.contains(key) {
            ui.caption(&format!(
                "{} · {}",
                short(key, 28),
                ui.l("未转换，保留原文", "Preserved in source")
            ))
        } else {
            ui.button(
                &format!("knowledge-field-{i}"),
                &short(&format!("{}  ·  {}", key, field_type(ui, kind)), 23),
                false,
                move |v, _| {
                    v.workbench.set("knowledge-prop-name", name.clone());
                    v.workbench.set("knowledge-prop-value", value.clone());
                    v.workbench.knowledge.field_kind = Some(kind);
                    v.workbench.knowledge.field_confirm = false;
                },
            )
        };
        panel = panel.child(
            row().child(label).child(
                text(short(&f.raw, ((ui.width - 260.) / 13.).max(12.) as usize))
                    .size(13.)
                    .color(ui.theme.kit.text_secondary),
            ),
        );
    }
    if !props.issues.is_empty() {
        panel = panel.child(ui.caption(ui.l(
            "含未知、重复或未闭合字段。请检查源文件，受影响字段不会被覆盖。",
            "Some fields are unknown, duplicated or incomplete. Affected fields are read-only.",
        )));
    }
    root = root.child(panel);
    let name = ui.value("knowledge-prop-name").trim();
    let selected = ui
        .state()
        .field_kind
        .or_else(|| props.fields.get(name).map(|a| a.kind))
        .unwrap_or(FieldType::Text);
    let mut types = row();
    for (i, t) in [
        FieldType::Text,
        FieldType::Date,
        FieldType::Number,
        FieldType::Person,
        FieldType::Status,
        FieldType::Tags,
        FieldType::List,
        FieldType::Boolean,
    ]
    .into_iter()
    .enumerate()
    {
        types = types.child(ui.button(
            &format!("knowledge-field-type-{i}"),
            field_type(ui, t),
            selected == t,
            move |v, _| {
                v.workbench.knowledge.field_kind = Some(t);
                v.workbench.knowledge.field_confirm = false;
            },
        ))
    }
    let values = ui
        .panel()
        .child(ui.input(
            "knowledge-prop-name",
            ui.l(
                "属性名称，例如 owner 或 due",
                "Property name, e.g. owner or due",
            ),
        ))
        .child(types)
        .child(ui.input(
            "knowledge-prop-value",
            match selected {
                FieldType::Date => "YYYY-MM-DD",
                FieldType::Boolean => "true / false",
                FieldType::Tags | FieldType::List => ui.l(
                    "逗号分隔，或使用 JSON 数组",
                    "Comma separated or JSON array",
                ),
                _ => ui.l("属性值", "Property value"),
            },
        ));
    let changing = props.fields.get(name).is_some_and(|f| f.kind != selected);
    let confirm = ui.state().field_confirm && changing;
    let ok = ui.button(
        "knowledge-field-write",
        if confirm {
            ui.l("确认转换字段类型", "Confirm type conversion")
        } else {
            ui.l("写入文档属性", "Update note")
        },
        true,
        move |v, c| {
            let key = v.workbench.value("knowledge-prop-name").trim();
            let input = v.workbench.value("knowledge-prop-value");
            let Some(content) = v.snapshot.doc_contents.iter().find(|d| d.doc_id == id) else {
                return;
            };
            match properties::set_property(&content.markdown, key, input, selected, confirm) {
                Ok(value) => {
                    v.workbench.knowledge.field_confirm = false;
                    if let Ok(plan) =
                        repair::replace_note(&v.snapshot, v.active_workspace_id, id, value)
                    {
                        apply(v, plan, c)
                    }
                }
                Err(properties::PropertyError::Ambiguous) if changing && !confirm => {
                    v.workbench.knowledge.field_confirm = true;
                    status(
                        v,
                        "换类型可能改变数据含义，请核对新值再确认",
                        "Confirm the new type and its value before changing this property.",
                    )
                }
                Err(_) => status(
                    v,
                    "无法安全转换。请检查格式、字段类型和原文。",
                    "Cannot safely convert. Check the value, type and source.",
                ),
            }
        },
    );
    root.child(
        values.child(
            row()
                .child(ok)
                .child(ui.open(id, 0, "knowledge-source-open")),
        ),
    )
}

fn save_query(v: &mut View, c: &mut Ctx) {
    let key = v.workbench.value("knowledge-query-name").trim().to_owned();
    let input = v.workbench.value("knowledge-query").trim().to_owned();
    if key.is_empty()
        || key.contains(['#', '|', '[', ']', '\n'])
        || key.len() > 128
        || Query::parse(&input).is_none()
    {
        status(
            v,
            "请填写有效的名称和查询",
            "Provide a valid name and query",
        );
        return;
    }
    let space = v.active_workspace_id;
    let mut saved = Saved::read(&v.snapshot, space);
    saved.queries.insert(key, input);
    if saved.save(&mut v.snapshot, space) {
        status(v, "已保存动态查询", "Saved a live query");
        v.project_changed(c);
    }
}

fn filters(ui: &Frame<'_>) -> Div {
    let mut root=ui.panel()
        .child(ui.heading(ui.l("筛选笔记","Filter notes")))
        .child(ui.input("knowledge-query",ui.l("示例：path:项目 tag:设计 owner:林 task:open","Example: path:Project tag:work owner:Alex task:open")))
        .child(ui.caption(ui.l("可组合 path:、tag:、字段:值、task:open、due:week、backlink:页面 和文字，空格分隔。","Combine path:, tag:, field:value, task:open, due:week, backlink:note and words. Quote spaces.")))
        .child(row().child(ui.button("knowledge-due",ui.l("本周未完成","Open this week"),false,|v,_|{
            v.workbench.set("knowledge-query","task:open due:week");v.workbench.knowledge.offset=0;
        })).child(ui.button("knowledge-clear",ui.l("清除","Clear"),false,|v,_|{
            v.workbench.set("knowledge-query","");v.workbench.set("knowledge-query-name","");v.workbench.knowledge.base=None;v.workbench.knowledge.offset=0;
        })))
        .child(ui.input("knowledge-query-name",ui.l("保存为…","Save as…")))
        .child(ui.button("knowledge-save-query",ui.l("保存查询","Save query"),true,save_query));
    let saved = Saved::read(&ui.v.snapshot, ui.v.active_workspace_id);
    for (i, (key, input)) in saved.queries.into_iter().enumerate() {
        let select_name = key.clone();
        let remove = key.clone();
        let id = ui.id;
        let mut line = row().child(ui.button(
            &format!("knowledge-query-use-{i}"),
            &short(&key, 20),
            false,
            move |v, _| {
                v.workbench.set("knowledge-query-name", select_name.clone());
                v.workbench.set("knowledge-query", input.clone());
                v.workbench.knowledge.base = None;
                v.workbench.knowledge.offset = 0;
            },
        ));
        if ui.page().meta.kind == "doc" && !ui.page().path.ends_with(".base") {
            let embed = format!("![[?{key}]]");
            line = line.child(ui.button(
                &format!("knowledge-embed-{i}"),
                ui.l("嵌入当前文档", "Embed in note"),
                false,
                move |v, c| library::append(v, id, &embed, c),
            ));
        }
        root = root.child(line.child(ui.button(
            &format!("knowledge-query-delete-{i}"),
            ui.l("移除", "Remove"),
            false,
            move |v, c| {
                let space = v.active_workspace_id;
                let mut saved = Saved::read(&v.snapshot, space);
                saved.queries.remove(&remove);
                if saved.save(&mut v.snapshot, space) {
                    v.project_changed(c)
                }
            },
        )));
    }
    root
}
pub fn views(ui: &Frame<'_>) -> Div {
    let mut root = column().child(filters(ui));
    let mut controls = row();
    let state = ui.state();
    for (i, (mode, zh, en)) in [
        (Mode::Table, "表格", "Table"),
        (Mode::Cards, "卡片", "Cards"),
        (Mode::Kanban, "看板", "Board"),
        (Mode::Calendar, "日历", "Calendar"),
    ]
    .into_iter()
    .enumerate()
    {
        controls = controls.child(ui.button(
            &format!("knowledge-mode-{i}"),
            ui.l(zh, en),
            state.mode == mode,
            move |v, _| {
                v.workbench.knowledge.mode = mode;
                v.workbench.knowledge.offset = 0;
            },
        ));
    }
    root = root.child(controls);
    let mut files = row();
    let mut any = false;
    for (&id, page) in &ui.index.pages {
        if page.path.to_ascii_lowercase().ends_with(".base") {
            any = true;
            files = files.child(ui.button(
                &format!("knowledge-base-{id}"),
                &short(&page.path, 22),
                state.base == Some(id),
                move |v, _| {
                    let k = &mut v.workbench.knowledge;
                    k.base = if k.base == Some(id) { None } else { Some(id) };
                    k.offset = 0;
                },
            ));
        }
    }
    if any {
        root = root.child(files)
    }
    let selected = state.base.and_then(|id| ui.index.pages.get(&id));
    let mut base = None;
    if let Some(page) = selected {
        match bases::parse_base(&page.text) {
            Ok(parsed) => {
                let mut info = ui
                    .panel()
                    .child(ui.heading(&format!("{} · {}", page.path, parsed.name)))
                    .child(ui.caption(&parsed.columns.join("   ·   ")));
                if !parsed.warnings.is_empty() {
                    info = info.child(ui.caption(ui.l(
                        "有不支持的项，已保留原文件",
                        "Unsupported options retained in original file",
                    )));
                    for warning in parsed.warnings.iter().take(6) {
                        info = info.child(ui.caption(&short(warning, 96)));
                    }
                }
                root = root.child(info.child(ui.open(page.meta.id, 0, "knowledge-view-source")));
                base = Some(parsed);
            }
            Err(msg) => return root.child(ui.caption(&msg)),
        }
    } else if state.base.is_some() {
        return root.child(ui.caption(ui.l("此视图已移除", "This view was removed")));
    }
    let Some(q) = Query::parse(ui.value("knowledge-query")) else {
        return root.child(ui.caption(ui.l("请检查查询语法", "Check query syntax")));
    };
    let graph = ui.index.graph();
    let mut matches = ui
        .index
        .pages
        .values()
        .filter(|p| {
            p.meta.kind == "doc"
                && !p.path.ends_with(".base")
                && q.matches(p, &ui.index, &graph)
                && base.as_ref().is_none_or(|b| b.matches(p))
        })
        .collect::<Vec<_>>();
    matches.sort_by_key(|p| p.path.as_str());
    if let Some(limit) = base.as_ref().and_then(|v| v.limit) {
        matches.truncate(limit)
    }
    let len = matches.len();
    if len == 0 {
        return root.child(ui.caption(ui.l("当前条件下没有文档", "No matching notes")));
    }
    let mut columns = base.map(|v| v.columns).unwrap_or_else(|| {
        vec![
            "file.name".to_owned(),
            "status".into(),
            "owner".into(),
            "due".into(),
        ]
    });
    columns.truncate(12);
    if state.mode == Mode::Calendar {
        matches.sort_by_key(|p| query::date(p))
    }
    let start = state.offset.min((len - 1) / 24 * 24);
    let visible = &matches[start..(start + 24).min(len)];
    root = root.child(ui.caption(&format!("{}  ·  {len}", ui.l("关联文档", "Matching notes"))));
    let records = match state.mode {
        Mode::Kanban => kanban(ui, visible),
        Mode::Calendar => calendar(ui, visible),
        Mode::Table | Mode::Cards => list(ui, visible, &columns),
    };
    root.child(records).child(ui.pager(len, 24))
}

fn open_item(ui: &Frame<'_>, p: &Page<'_>, scope: &str) -> Div {
    let id = p.meta.id;
    ui.button(
        &format!("knowledge-item-{scope}-{id}"),
        &short(&p.path, 14),
        false,
        move |v, c| {
            select(v, id, c);
            v.workbench.knowledge.tab = Section::Properties;
        },
    )
}
fn list(ui: &Frame<'_>, pages: &[&Page<'_>], cols: &[String]) -> Div {
    let cards = ui.state().mode == Mode::Cards;
    let mut out = if cards { row() } else { column() };
    if !cards {
        out = out.child(ui.caption(&cols.join("  ·  ")));
    }
    for &p in pages {
        let id = p.meta.id;
        let mut block = if cards {
            ui.panel().w(if ui.width >= 540. {
                (ui.width - 12.) / 2.
            } else {
                ui.width
            })
        } else {
            row().p(8.).rounded(8.).bg(ui.theme.kit.surface)
        };
        block = block.child(open_item(ui, p, "list"));
        for k in cols {
            let value = bases::column(p, k);
            if !value.is_empty() {
                block = block.child(
                    text(short(&format!("{k}  {value}"), 30))
                        .size(12.)
                        .color(ui.theme.kit.text_secondary),
                );
            }
        }
        if cards {
            let snippet = p.text[p.doc.properties.body..].trim();
            block = block.child(crate::text_wrap::wrapped_text(
                &short(snippet, 65),
                ((ui.width / 2. - 48.) / 11.).max(12.) as usize,
                12.,
                ui.theme.kit.text_secondary,
                400,
            ))
        }
        block = block.child(
            row()
                .child(ui.open(id, 0, &format!("knowledge-list-open-{id}")))
                .child(ui.button(
                    &format!("knowledge-board-add-{id}"),
                    ui.l("放入画布", "To canvas"),
                    false,
                    move |v, _| {
                        v.workbench.knowledge.assigned = Some(id);
                        v.workbench.knowledge.tab = Section::Board;
                    },
                )),
        );
        out = out.child(block);
    }
    out
}
fn calendar(ui: &Frame<'_>, pages: &[&Page<'_>]) -> Div {
    let mut dates = BTreeMap::<String, Vec<&Page<'_>>>::new();
    for &p in pages {
        let mut date = query::date(p);
        if date.is_empty() {
            date = ui.l("未设置日期", "Undated").into()
        }
        dates.entry(date).or_default().push(p);
    }
    let mut root = column();
    for (date, entries) in dates {
        let mut day = row();
        for p in entries {
            day = day.child(open_item(ui, p, "cal"))
        }
        root = root.child(ui.panel().child(ui.heading(&date)).child(day));
    }
    root
}
fn change_status(v: &mut View, id: u64, state: &str, c: &mut Ctx) {
    let Some(doc) = v.snapshot.doc_contents.iter().find(|d| d.doc_id == id) else {
        return;
    };
    let props = properties::Properties::parse(&doc.markdown);
    let name = ["status", "state", "状态"]
        .into_iter()
        .find(|k| props.fields.contains_key(*k))
        .unwrap_or("status");
    let Ok(md) = properties::set_property(&doc.markdown, name, state, FieldType::Status, false)
    else {
        status(v, "请先核对字段类型", "Confirm the field type first");
        return;
    };
    if let Ok(plan) = repair::replace_note(&v.snapshot, v.active_workspace_id, id, md) {
        apply(v, plan, c)
    }
}
fn kanban(ui: &Frame<'_>, pages: &[&Page<'_>]) -> Div {
    let defaults = [
        ui.l("待办", "To do"),
        ui.l("进行中", "In progress"),
        ui.l("已完成", "Done"),
    ];
    let mut buckets = defaults
        .iter()
        .map(|v| (v.to_string(), Vec::new()))
        .collect::<Vec<_>>();
    for &p in pages {
        let name = query::status(p);
        if name.is_empty() {
            buckets[0].1.push(p);
        } else if let Some(bucket) = buckets.iter_mut().find(|(k, _)| *k == name) {
            bucket.1.push(p)
        } else {
            buckets.push((name, vec![p]));
        }
    }
    let width = if ui.width > 610. {
        (ui.width - 20.) / 3.
    } else {
        ui.width
    };
    let mut lanes = row().items_start();
    for (i, (name, items)) in buckets.into_iter().enumerate() {
        let drop_on = ui.e.clone();
        let destination = name.clone();
        let mut lane = ui
            .panel()
            .id(format!("knowledge-drop-{i}"))
            .w(width)
            .min_h(96.)
            .on_mouse_up(move |_, _, app| {
                drop_on.update(app, |v, c| {
                    if let Some(item) = v.workbench.knowledge.dragged.take() {
                        change_status(v, item, &destination, c);
                        c.notify();
                        true
                    } else {
                        false
                    }
                })
            })
            .child(ui.heading(&format!("{} · {}", short(&name, 11), items.len())));
        for p in items {
            let id = p.meta.id;
            let action = ui.e.clone();
            let card = v_flex()
                .id(format!("knowledge-drag-{id}"))
                .w_full()
                .p(7.)
                .gap(5.)
                .rounded(7.)
                .bg(ui.theme.canvas_bg)
                .cursor(CursorStyle::Grabbing)
                .on_mouse_down(move |_, _, app| {
                    action.update(app, |v, c| {
                        v.workbench.knowledge.dragged = Some(id);
                        c.notify();
                        false
                    })
                })
                .child(
                    text(short(&p.meta.title, 11))
                        .size(13.)
                        .color(ui.theme.kit.text_primary),
                )
                .child(
                    text(short(&query::date(p), 12))
                        .size(11.)
                        .color(ui.theme.kit.text_secondary),
                );
            let mut buttons = row();
            for (k, &to) in defaults.iter().enumerate() {
                if to == name {
                    continue;
                }
                let action = ui.e.clone();
                buttons = buttons.child(
                    div()
                        .id(format!("knowledge-move-{id}-{k}"))
                        .px(4.)
                        .py(3.)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            action.update(app, |v, c| {
                                change_status(v, id, to, c);
                                c.notify();
                            })
                        })
                        .child(text(to).size(11.).color(ui.theme.kit.accent)),
                );
            }
            lane = lane.child(card.child(buttons));
        }
        lanes = lanes.child(lane);
    }
    column()
        .child(ui.caption(ui.l(
            "将卡片拖到目标列，或点卡片上的状态。变更会写回笔记属性。",
            "Drop cards onto lanes or choose a status. Changes are written to the note.",
        )))
        .child(lanes)
}
